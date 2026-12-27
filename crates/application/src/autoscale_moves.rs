//! The autoscaler's moves of apps off a server (decision 0071): off one it means to remove, and off a busy one.

use weft_domain::{EnvTarget, MoveCause, Project, ProjectId, ServerId};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, DeploymentStore, DomainStore, EdgeStore, Ids, JobQueue,
    MetricStore, MoveStore, ProjectStore, Sealer, ServerStore, SpreadStore, TellsOfMoves, TellsOfServers,
};

use crate::autoscale_reads::AppRows;
use crate::autoscaling::{AUTOSCALER, AutoscaleError, Autoscaling};
use crate::moving::MoveError;
use crate::only_builds::BuildsKept;
use crate::whereabouts::Whereabouts;

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: ServerStore + MoveStore + SpreadStore + EdgeStore + TellsOfMoves<A> + TellsOfServers<A>,
    Cl: CloudStore,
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
        BuildsKept { deployments: self.deployments, bucket: self.bucket }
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
        let only_builds = self.builds().only_builds(projects, &whereabouts.placements).await?;
        Ok(Whereabouts { only_builds, ..whereabouts })
    }

    /// Drains `id`, moving its apps to the team's other servers one at a time (decision 0071): what it did, or
    /// `None` when another control plane got there first. The moves themselves are in the log as `Moving` books
    /// them; when the first app fits nowhere, or any has its only build there, the server is kept, and the log says why
    /// once. Where that cannot be told now, nothing is done or said, and the next look asks again.
    pub(crate) async fn drain_with_apps(
        &self,
        id: &ServerId,
    ) -> Result<Option<(String, bool)>, AutoscaleError> {
        match self.moving().drain_for(id.as_str(), MoveCause::Autoscaler, AUTOSCALER, &self.builds()).await {
            Ok(drained) if drained.moving.is_some() => Ok(Some((
                format!(
                    "draining {id} to remove it: its apps move to the team's other servers, one at a time"
                ),
                true,
            ))),
            Ok(_) | Err(MoveError::BucketUnread) => Ok(None),
            Err(kept) if kept.stops_a_drain() || matches!(kept, MoveError::Arriving { .. }) => {
                Ok(Some((format!("kept {id}: {kept}"), false)))
            }
            Err(other) => Err(other.into()),
        }
    }

    /// Moves an app off busy `from` to quiet `to` (decision 0093): what it did, or `None` when the store refused the
    /// booking because the pool changed since it was read.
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
