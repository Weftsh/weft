//! The deploy that is to start a stopped app as it goes live (decision 1829): the newest that somebody asked for since the
//! stop. It is noted on the project before its build is queued, or a server handed the build would read in its table that
//! the app is stopped, and refuse it (`Note` in `specs/tla/ProjectStop.tla`).

use weft_domain::{BuildEnd, EnvTarget, Job, Project, Revision, RevisionId, Stop};
use weft_ports::{
    Clock, DeploymentStore, Ids, JobQueue, MoveStore, ProjectStore, ProjectStoreError, ServerStore,
    SpreadStore,
};

use crate::builds::{BuildError, Builds};
use crate::deployments::{ATTEMPTS, DeployError};
use crate::free_gate::PlanGate;

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
    G: PlanGate,
> Builds<'_, Q, D, S, I, C, G>
{
    /// `queue` for `revision`, just added, which somebody asked for: noted first as the deploy that starts `project`, where
    /// that was stopped as their request read it. One that cannot be noted is not built: it ends as failed.
    pub(crate) async fn queue_to_start(
        &self,
        projects: &impl ProjectStore,
        project: &Project,
        revision: Revision,
    ) -> Result<(Revision, Job), BuildError> {
        let stop = project.stopped.as_ref().filter(|_| revision.environment == EnvTarget::Production);
        if let Some(stop) = stop
            && let Err(error) = self.note(projects, stop, &revision).await
        {
            let end = BuildEnd::Failed(error.to_string());
            self.deployments().finish(&project.id, &revision.id, end, Vec::new(), None, None).await?;
            return Err(error.into());
        }
        self.queue(project, revision, false).await
    }

    /// Notes `revision` for `stop`, the one its request read, and for no other: the app may run again since, or be stopped
    /// once more. A newer deploy that is noted by then stays: this one is refused as it comes to be built.
    async fn note(
        &self,
        projects: &impl ProjectStore,
        stop: &Stop,
        revision: &Revision,
    ) -> Result<(), DeployError> {
        let unavailable = |error: ProjectStoreError| DeployError::Unavailable(error.to_string());
        let (project, id) = (&revision.project, &revision.id);
        let mut noted = stop.starts_with.clone();
        for _ in 0..ATTEMPTS {
            if let Some(other) = &noted
                && self.is_newer(other, revision).await?
            {
                return Ok(());
            }
            if projects.starts_with(project, id, stop.number, noted.as_ref()).await.map_err(unavailable)? {
                return Ok(());
            }
            let now = projects.by_id(project).await.map_err(unavailable)?.and_then(|now| now.stopped);
            let Some(now) = now.filter(|now| now.number == stop.number) else { return Ok(()) };
            noted = now.starts_with;
        }
        Err(DeployError::Unavailable("others deployed this app at the same moment: deploy again".to_owned()))
    }

    /// Whether `other` was asked for after `revision`, by the order the store keeps them in. One it does not have is not.
    async fn is_newer(&self, other: &RevisionId, revision: &Revision) -> Result<bool, DeployError> {
        let made = self.deployments.revisions(&revision.project).await?;
        // Newest first.
        let newer = made.iter().find(|deploy| deploy.id == *other || deploy.id == revision.id);
        Ok(newer.is_some_and(|deploy| deploy.id == *other))
    }
}
