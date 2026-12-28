//! The autoscaler's moves of apps off a server (decision 0071): off one it means to remove, and off a busy one.

use weft_domain::{Activity, EnvTarget, MoveCause, Pool, Project, ProjectId, Scaling, ServerId, Standing};
use weft_ports::{
    ActivityStore, AlertStore, Clock, DeploymentStore, DomainStore, EdgeStore, Ids, JobQueue, MetricStore,
    MoveStore, ProjectStore, Sealer, ServerStore, SpreadStore, TellsOfClouds, TellsOfMoves, TellsOfServers,
};

use crate::autoscale_reads::AppRows;
use crate::autoscaling::{AUTOSCALER, AutoscaleError, Autoscaling};
use crate::moving::MoveError;
use crate::only_builds::{BuildsKept, only_builds};
use crate::whereabouts::Whereabouts;

/// What came of acting on a decision, in the activity log's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Did {
    /// The log says it already: it was written in the step that did it.
    Told(Activity),
    /// What there is to say, and whether anything was done.
    ToTell(String, bool),
}

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: ServerStore + MoveStore + SpreadStore + EdgeStore + TellsOfMoves<A> + TellsOfServers<A>,
    Cl: TellsOfClouds<A>,
    Q: JobQueue,
    A: ActivityStore + AlertStore,
    Pr: ProjectStore,
    D: DomainStore,
    Me: MetricStore,
    Dp: DeploymentStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Where the team's builds are kept, which every move asks before it is booked.
    pub(crate) fn builds(&self) -> BuildsKept<'_, Dp> {
        BuildsKept { deployments: self.deployments, bucket: self.kept }
    }

    /// The team's projects and where their apps are, by `apps`, its part of what a pass read; read now where the pass did
    /// not ask.
    pub(crate) async fn located(
        &self,
        apps: Option<AppRows>,
    ) -> Result<(Vec<Project>, Whereabouts), AutoscaleError> {
        let Some(mut apps) = apps else {
            let projects = self.projects.list(self.team).await?;
            let whereabouts = self.whereabouts(&projects).await?;
            return Ok((projects, whereabouts));
        };
        let only_builds = apps.only_builds.take();
        let (projects, whereabouts) = self.moving().whereabouts_by(apps).await?;
        let whereabouts = match only_builds {
            Some(only_builds) => Whereabouts { only_builds, ..whereabouts },
            None => self.with_only_builds(&projects, whereabouts).await?,
        };
        Ok((projects, whereabouts))
    }

    /// Where the team's apps are, with those of `projects`, all of the team's, that no other server can get the build of.
    pub(crate) async fn whereabouts(&self, projects: &[Project]) -> Result<Whereabouts, AutoscaleError> {
        self.with_only_builds(projects, self.moving().whereabouts().await?).await
    }

    async fn with_only_builds(
        &self,
        projects: &[Project],
        whereabouts: Whereabouts,
    ) -> Result<Whereabouts, AutoscaleError> {
        let only_builds =
            only_builds(self.deployments, self.bucket, projects, &whereabouts.placements).await?;
        Ok(Whereabouts { only_builds, ..whereabouts })
    }

    /// Drains the server `decision` says, or keeps one it was removing, because of `why`, which the log says in the step
    /// that does it (`specs/tla/StepTold.tla`); `None` when another control plane (or a person) got there first.
    pub(crate) async fn stand_as(
        &self,
        decision: &Scaling,
        pool: &Pool,
        why: &str,
    ) -> Result<Option<Did>, AutoscaleError> {
        let (id, from, to, what) = match decision {
            Scaling::Drain(id) if pool.servers.iter().any(|s| &s.id == id && s.apps > 0) => {
                return self.drain_with_apps(id, why).await;
            }
            Scaling::Drain(id) => {
                let what = format!("draining {id}, which runs no apps, to remove it");
                (id, Standing::Active, Standing::Draining, what)
            }
            Scaling::Undrain(id) => {
                let what = format!("kept {id}, which was being removed");
                (id, Standing::Draining, Standing::Active, what)
            }
            _ => return Ok(None),
        };
        let word = self.moving().word(AUTOSCALER, what, why.to_owned());
        // A drain it begins is its own, and held to its rules; one that ends may be anybody's by now.
        let begins = to == Standing::Draining;
        let stands = self.servers.stand_telling(self.activity, id, from, to, begins, &word).await?;
        Ok(stands.then_some(Did::Told(word.entry)))
    }

    /// Drains `id`, moving its apps to the team's other servers one at a time (decision 0071): what it did, or
    /// `None` when another control plane got there first. The moves themselves are in the log as `Moving` books
    /// them; when the first app fits nowhere, or any has its only build there, the server is kept, and the log says why
    /// once. Where the bucket does not hold such a build yet, or cannot be asked, nothing is done or said, and the next
    /// look asks again.
    pub(crate) async fn drain_with_apps(
        &self,
        id: &ServerId,
        why: &str,
    ) -> Result<Option<Did>, AutoscaleError> {
        let (cause, builds) = (MoveCause::Autoscaler, self.builds());
        match self.moving().drain_for(id.as_str(), cause, AUTOSCALER, why, &builds).await {
            Ok(drained) => Ok(drained.told.map(Did::Told)),
            Err(MoveError::BucketUnread | MoveError::BuildsNotInBucket { .. }) => Ok(None),
            Err(kept) if kept.stops_a_drain() || matches!(kept, MoveError::Arriving { .. }) => {
                Ok(Some(Did::ToTell(format!("kept {id}: {kept}"), false)))
            }
            Err(other) => Err(other.into()),
        }
    }

    /// Moves an app off busy `from` to quiet `to` (decision 0093): what it did, or `None` when the store refused the
    /// booking because the pool changed since it was read, or `to` could not get the app's build.
    pub(crate) async fn relieve(
        &self,
        from: &ServerId,
        to: &ServerId,
        project: &ProjectId,
        environment: EnvTarget,
    ) -> Result<Option<(String, bool)>, AutoscaleError> {
        let moving = self.moving();
        if moving.relieve(from, to, project, environment, &self.builds()).await?.is_none() {
            return Ok(None);
        }
        let app = moving.app(project, environment).await?;
        Ok(Some((format!("moving {app} from {from} to {to}"), true)))
    }
}
