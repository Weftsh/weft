//! A deploy queued: its revision made, then its build, in a queue that holds each project to its most waiting
//! (`MOST_WAITING_JOBS`).

use weft_domain::{
    BuildEnd, GitHubIds, Job, JobId, JobKind, Lease, MOST_WAITING_JOBS, Project, Revision, RevisionId,
};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, JobQueueError, MoveStore, ServerStore, SpreadStore};

use crate::builds::{BuildError, Builds};
use crate::free_gate::PlanGate;

/// What whoever deploys a project has read of it, so that nothing of it is read twice.
#[derive(Debug, Clone, Copy)]
pub struct ReadToDeploy<'a> {
    /// Its deployments, the newest first.
    pub made: &'a [Revision],
    /// How much of the work asked for in it had not ended, as `JobQueue::open` counts it.
    pub open: usize,
}

/// Refuses a deploy of a project whose queue was full, with `open` in it, before anything of it is made. Two asked for at
/// once may both find the last place free: the queue gives it to one, and the other's revision fails with why.
pub(crate) fn room_among(open: usize) -> Result<(), BuildError> {
    if open < MOST_WAITING_JOBS {
        return Ok(());
    }
    Err(JobQueueError::Full(MOST_WAITING_JOBS).into())
}

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
    G: PlanGate,
> Builds<'_, Q, D, S, I, C, G>
{
    /// `room_among` by the queue as it is now.
    pub(crate) async fn room_for(&self, project: &Project) -> Result<(), BuildError> {
        room_among(self.jobs.open(&project.id).await?)
    }

    /// A deploy as the revision `id`, made beforehand, of a project just found to have room for it (`room_for`). Its build
    /// is not queued yet: `queue`, or `queue_to_start` for one that somebody asked for.
    pub(crate) async fn add_as(
        &self,
        project: &Project,
        branch: &str,
        commit: Option<String>,
        id: RevisionId,
        github: Option<GitHubIds>,
        commit_message: Option<String>,
    ) -> Result<Revision, BuildError> {
        let deployments = self.deployments();
        let revision = deployments.made(project, branch, commit, id, github, commit_message)?;
        Ok(deployments.add(revision).await?)
    }

    /// The build of `revision`, just made, queued, `pushed` when a push started it (may skip).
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
