//! No move is booked for an app that has its only build on the server it would leave (decision 0071,
//! `BooksWhatCanGo` in `specs/tla/UnroutedMoves.tla`): it was deployed from a folder, and the team has no bucket, so
//! no other server can ever get the build. A drain asks it of every app on the server before it moves any, and of
//! each as its turn comes; the autoscaler's moves ask it of theirs. The autoscaler asks it of the apps of every team
//! without a bucket at once as well, as each pass begins, and chooses none of them (`specs/tla/Autoscaler.tla`).

use std::collections::BTreeSet;

use weft_domain::{
    EnvTarget, MoveCause, Placement, Project, ProjectId, ServerId, only_build_here, routed_as,
};
use weft_ports::{
    ActivityStore, Clock, DeploymentStore, DeploymentStoreError, DomainStore, Ids, MoveStore, ProjectStore,
    ServerStore, SpreadStore, TellsOfMoves, TellsOfServers,
};

use crate::cloud_errors::listed;
use crate::moving::{MoveError, Moving};
use crate::moving_target::Next;

/// Apps with their only build on the server they run on.
pub(crate) type OnlyBuilds = BTreeSet<(ProjectId, EnvTarget)>;

/// Where a team's builds are kept, which every booking of a move asks.
#[derive(Debug)]
pub struct BuildsKept<'a, R: ?Sized> {
    pub deployments: &'a R,
    /// Whether the team has a bucket, which keeps its builds for every server; `None` when that could not be read.
    pub bucket: Option<bool>,
}

impl<R: DeploymentStore + ?Sized> BuildsKept<'_, R> {
    /// Whether the app has its only build on the server it runs on; `None` when that cannot be told now. With a bucket
    /// no deployment is read.
    pub(crate) async fn only_here(
        &self,
        project: &ProjectId,
        app: EnvTarget,
    ) -> Result<Option<bool>, MoveError> {
        if self.bucket == Some(true) {
            return Ok(Some(false));
        }
        let revisions = self.deployments.revisions(project).await?;
        let alias = self.deployments.alias(project).await?;
        Ok(only_build_here(self.bucket, &routed_as(app, alias.current(), &revisions)))
    }

    /// Those of `projects`' apps in `placements` that have their only build on the server they run on, or may have where
    /// that cannot be told now. Their deployments are read once for them all, no other team's are, and with a bucket none.
    pub(crate) async fn only_builds<'p>(
        &self,
        projects: impl IntoIterator<Item = &'p Project>,
        placements: &[Placement],
    ) -> Result<OnlyBuilds, DeploymentStoreError> {
        let placed: BTreeSet<&ProjectId> = placements.iter().map(|p| &p.project).collect();
        let ids = projects.into_iter().map(|p| &p.id).filter(|id| placed.contains(id));
        let ids: Vec<ProjectId> = ids.cloned().collect();
        if self.bucket == Some(true) || ids.is_empty() {
            return Ok(BTreeSet::new());
        }
        let routed = self.deployments.routed(&ids).await?;
        let standing = self.deployments.standing(&ids).await?;
        let mut only_here = BTreeSet::new();
        for (stands, newest) in standing.into_iter().zip(routed) {
            let production = stands.production.as_ref().map(|r| r.id.clone());
            // What production serves may be older than its branch's newest, which is all `routed` has.
            let revisions: Vec<_> = newest.ready.into_iter().chain(stands.production).collect();
            for app in [EnvTarget::Production, EnvTarget::Preview] {
                let routed = routed_as(app, production.as_ref(), &revisions);
                if only_build_here(self.bucket, &routed) != Some(false) {
                    only_here.insert((stands.project.clone(), app));
                }
            }
        }
        Ok(only_here)
    }
}

impl<S, P, A, D, I, C> Moving<'_, S, P, A, D, I, C>
where
    S: ServerStore + MoveStore + SpreadStore + TellsOfMoves<A> + TellsOfServers<A> + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// `target_for_next`, refused when that app has its only build on `from`.
    pub(crate) async fn next_that_can_go<R: DeploymentStore + ?Sized>(
        &self,
        from: &ServerId,
        cause: MoveCause,
        builds: &BuildsKept<'_, R>,
    ) -> Result<Option<Next>, MoveError> {
        let target = self.target_for_next(from, cause).await?;
        self.all_can_go(from, target.iter().map(|next| &next.app), builds).await?;
        Ok(target)
    }

    /// Refuses when any of `apps`, placed on `from`, has its only build there, naming each, or when that cannot be told.
    pub(crate) async fn all_can_go<'p, R: DeploymentStore + ?Sized>(
        &self,
        from: &ServerId,
        apps: impl Iterator<Item = &'p Placement>,
        builds: &BuildsKept<'_, R>,
    ) -> Result<(), MoveError> {
        let mut only_here = Vec::new();
        for app in apps {
            match builds.only_here(&app.project, app.environment).await? {
                Some(true) => only_here.push(self.app(&app.project, app.environment).await?),
                Some(false) => {}
                None => return Err(MoveError::BucketUnread),
            }
        }
        if only_here.is_empty() {
            return Ok(());
        }
        Err(MoveError::OnlyBuildsHere { server: from.to_string(), apps: only_here })
    }
}

/// What a person reads of `apps`, each with its only build on `server`, and what to do about it.
pub(crate) fn only_builds_here(server: &str, apps: &[String]) -> String {
    let (builds, was, it, its_repository) = match apps {
        [_] => ("build", "was", "it", "it from its repository"),
        _ => ("builds", "were", "them", "them from their repositories"),
    };
    format!(
        "no other server can get the {builds} of {}, which {was} deployed from a folder (connect a bucket with `weft \
         storage connect` and deploy {it} again, or deploy {its_repository}): {server} keeps its apps",
        listed(apps)
    )
}
