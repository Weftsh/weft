//! A build's end, in two stores: its job's in the queue, then its deployment's (`specs/tla/Deploys.tla`). The queue holds
//! the job as untold until both are kept, so what a control plane that stopped or a store that failed left between the
//! two is ended by the server's retried report, or by the next look for builds that ran out.

use weft_domain::{Job, Revision, RevisionId, RevisionStatus};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore};

use super::{BuildError, Builds};
use crate::deployments::DeployError;
use crate::traced_jobs::{Traced, span};

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
> Builds<'_, Q, D, S, I, C>
{
    /// Ends a job's deployment as the job ended (`apply`), then has the queue let go of it.
    pub(super) async fn end(
        &self,
        job: &Job,
        skipped: Option<String>,
        warnings: Vec<String>,
        built: Option<String>,
        commit_message: Option<String>,
    ) -> Result<Revision, BuildError> {
        let ended = self.apply(job, skipped, warnings, built, commit_message).await?;
        self.told(job).await?;
        Ok(ended)
    }

    /// Has the queue let go of a deploy's build that ended: no other job is held.
    pub(crate) async fn told(&self, job: &Job) -> Result<(), BuildError> {
        if job.kind.is_deploy() {
            Traced(self.jobs).told(&job.id).await?;
        }
        Ok(())
    }

    /// Fails the builds whose last attempt ran out of lease, and those that failed earlier with their deployment not
    /// ended, and returns the deployments that failed with them. One that cannot be ended now holds up no other: the
    /// queue hands it out again.
    pub async fn expire(&self) -> Result<Vec<RevisionId>, BuildError> {
        let (queue, now) = (Traced(self.jobs), self.clock.now());
        let mut ended = queue.expire(now).await?;
        ended.extend(queue.untold(now).await?);
        let mut failed = Vec::new();
        // A rebuild that ran out fails nothing: the deployment stands, and the server asks again.
        for job in ended.iter().filter(|job| job.kind.only_for().is_none()) {
            match self.fail(job).await {
                Ok(revision) => failed.extend(revision),
                Err(error) => span(job).in_scope(
                    || tracing::warn!(%error, "its deployment is not ended yet: it is tried again"),
                ),
            }
        }
        Ok(failed)
    }

    /// Fails the deployment of a build that failed, and returns it if it did. One that is gone, or that ended some
    /// other way, has nothing left to end.
    async fn fail(&self, job: &Job) -> Result<Option<RevisionId>, BuildError> {
        let ended = match self.apply(job, None, Vec::new(), None, None).await {
            Ok(revision) => Some(revision),
            Err(BuildError::Deploy(DeployError::UnknownRevision(_) | DeployError::Status(_))) => None,
            Err(error) => return Err(error),
        };
        self.told(job).await?;
        Ok(ended.filter(|revision| revision.status == RevisionStatus::Failed).map(|revision| revision.id))
    }
}
