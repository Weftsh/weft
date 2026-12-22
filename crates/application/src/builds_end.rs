//! A build's end, in two stores: its job's in the queue, then its deployment's (`specs/tla/Deploys.tla`). The queue holds
//! the job as untold until both are kept, so what a control plane that stopped or a store that failed left between the
//! two is ended by the server's retried report, or by the next look for builds that ran out.

use weft_domain::{Job, Revision, RevisionStatus, ServerId};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore};

use super::{BuildError, Builds};
use crate::Ended;
use crate::deployments::DeployError;
use crate::free_gate::PlanGate;
use crate::traced_jobs::{Traced, span};

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
    G: PlanGate,
> Builds<'_, Q, D, S, I, C, G>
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
    /// ended, and returns the deployments that failed with them. One that cannot be ended now holds up no other, and one
    /// that failed is held until its team is told (`let_go`): the queue hands each out again.
    pub async fn expire(&self) -> Result<Ended, BuildError> {
        let (queue, now) = (Traced(self.jobs), self.clock.now());
        let mut ran_out = queue.expire(now).await?;
        ran_out.extend(queue.untold(now).await?);
        let mut ended = Ended::default();
        // A rebuild that ran out fails nothing: the deployment stands, and the server asks again.
        for job in ran_out.iter().filter(|job| job.kind.only_for().is_none()) {
            match self.fail(job).await {
                Ok(Some(revision)) => {
                    ended.0.push(revision);
                    ended.1.push(job.id.clone());
                }
                Ok(None) => {}
                Err(error) => span(job).in_scope(
                    || tracing::warn!(%error, "its deployment is not ended yet: it is tried again"),
                ),
            }
        }
        Ok(ended)
    }

    /// Has the queue let go of the builds `ended` holds, whose teams are told.
    pub async fn let_go(&self, ended: &Ended) -> Result<(), BuildError> {
        for job in &ended.1 {
            Traced(self.jobs).told(job).await?;
        }
        Ok(())
    }

    /// Ends a deploy that waits with nothing of it built, failed for `why`, as one of `ended`. Whether it did: another of
    /// the team's servers may have taken it since, or its project may be deleted. A claim that fails after it loses
    /// nothing: the queue hands it out again (`expire`).
    pub(crate) async fn refuse(
        &self,
        server: &ServerId,
        job: &Job,
        why: String,
        ended: &mut Ended,
    ) -> Result<bool, BuildError> {
        let (queue, now) = (Traced(self.jobs), self.clock.now());
        let this = |candidate: &Job| candidate.id == job.id;
        let of = std::slice::from_ref(job.kind.app().0);
        let Some(held) = queue.claim(server, of, now, self.policy.lease, &this).await? else {
            return Ok(false);
        };
        let failed = queue.finish(&held.id, server, now, Err(why)).await?;
        let Some(revision) = self.fail(&failed).await? else { return Ok(false) };
        ended.0.push(revision);
        ended.1.push(failed.id);
        Ok(true)
    }

    /// Fails the deployment of a build that failed, and returns it if it did. One that is gone, or that ended some
    /// other way, has nothing left to end, and the queue lets go of it.
    async fn fail(&self, job: &Job) -> Result<Option<Revision>, BuildError> {
        let ended = match self.apply(job, None, Vec::new(), None, None).await {
            Ok(revision) => Some(revision),
            Err(BuildError::Deploy(DeployError::UnknownRevision(_) | DeployError::Status(_))) => None,
            Err(error) => return Err(error),
        };
        let failed = ended.filter(|revision| revision.status == RevisionStatus::Failed);
        if failed.is_none() || !job.kind.is_deploy() {
            self.told(job).await?;
        }
        Ok(failed)
    }
}
