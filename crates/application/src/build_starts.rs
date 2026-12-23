//! A deploy queued: its revision made, then its build, in a queue that holds each project to its most waiting
//! (`MOST_WAITING_JOBS`).

use weft_domain::{
    BuildEnd, GitHubIds, Job, JobId, JobKind, Lease, MOST_WAITING_JOBS, Project, Revision, RevisionId,
};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, JobQueueError, MoveStore, ServerStore, SpreadStore};

use crate::builds::{BuildError, Builds};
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
    /// Refuses a deploy of a project whose queue is full, before anything of it is made. Two asked for at once may
    /// both find the last place free: the queue gives it to one, and the other's revision fails with why.
    pub(crate) async fn room_for(&self, project: &Project) -> Result<(), BuildError> {
        if self.jobs.open(&project.id).await? < MOST_WAITING_JOBS {
            return Ok(());
        }
        Err(JobQueueError::Full(MOST_WAITING_JOBS).into())
    }

    /// A deploy as the revision `id`, made beforehand, of a project just found to have room for it (`room_for`).
    #[allow(clippy::too_many_arguments)] // pushed, github and commit_message stay named beside the revision id
    pub(crate) async fn start_as(
        &self,
        project: &Project,
        branch: &str,
        commit: Option<String>,
        pushed: bool,
        id: RevisionId,
        github: Option<GitHubIds>,
        commit_message: Option<String>,
    ) -> Result<(Revision, Job), BuildError> {
        let revision =
            self.deployments().start_as(project, branch, commit, id, github, commit_message).await?;
        self.queue(project, revision, pushed).await
    }

    /// The build of `revision`, just made, queued.
    pub(crate) async fn queue(
        &self,
        project: &Project,
        revision: Revision,
        pushed: bool,
    ) -> Result<(Revision, Job), BuildError> {
        let id =
            JobId::parse(&self.ids.next("job")).map_err(|e| JobQueueError::Unavailable(e.to_string()))?;
        let kind = JobKind::Build {
            project: project.id.clone(),
            revision: revision.id.clone(),
            repo: project.repo.clone(),
            branch: revision.branch.clone(),
            environment: revision.environment,
            commit: revision.commit.clone(),
            root: project.root.clone(),
            pushed,
            again: None,
            ahead: false,
        };
        let lease = Lease::new(self.policy.max_attempts, self.policy.max_renewals);
        let job = Job { id, kind, lease, created_at: self.clock.now() };
        match crate::traced_jobs::Traced(self.jobs).enqueue(job).await {
            Ok(job) => Ok((revision, job)),
            Err(full @ JobQueueError::Full(_)) => {
                let end = BuildEnd::Failed(full.to_string());
                self.deployments().finish(&project.id, &revision.id, end, Vec::new(), None, None).await?;
                Err(full.into())
            }
            Err(error) => Err(error.into()),
        }
    }
}
