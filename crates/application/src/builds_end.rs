//! A build's end, in two stores: its job's in the queue, then its deployment's (`specs/tla/Deploys.tla`). The queue
//! holds the job as untold until both are kept and the team is told, so what a control plane that stopped or a store
//! that failed left undone is carried on by the server's retried report, or by the next look at the queue, its server
//! gone too.

use weft_domain::{BuildEnd, Job, JobId, JobState, Revision, RevisionStatus, ServerId};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, JobQueueError, MoveStore, ServerStore, SpreadStore};

use super::unbuilt::REMOVED;
use super::{BuildError, Builds};
use crate::Ended;
use crate::deployments::DeployError;
use crate::ended::{BuildNotes, Reported};
use crate::free_gate::{PlanGate, deploy_of};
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
    /// `report_of` for the job `id`: what the deployment it was of is now.
    pub async fn report(
        &self,
        id: &JobId,
        server: &ServerId,
        end: BuildEnd,
        warnings: Vec<String>,
        commit: Option<String>,
        commit_message: Option<String>,
    ) -> Result<Revision, BuildError> {
        let job = self.jobs.get(id).await?.ok_or_else(|| JobQueueError::UnknownJob(id.clone()))?;
        let said = BuildNotes { warnings, commit, commit_message };
        Ok(self.report_of(&job, server, end, said).await?.revision)
    }

    /// Ends the deployment of a deploy's own build. One that was built is judged first: `report_of` holds its team's turn.
    pub(crate) async fn end_as(
        &self,
        job: &Job,
        end: BuildEnd,
        said: BuildNotes,
        building: Option<Revision>,
    ) -> Result<Reported, BuildError> {
        let Some(app) = deploy_of(job).filter(|_| end == BuildEnd::Ready) else {
            let deployments = self.deployments();
            let found = deployments.find(job.kind.app().0, job.kind.revision()).await?;
            return Ok(deployments.finish_found(found, end, said).await?);
        };
        self.goes_live(job, &app, said, building).await
    }

    /// Has the queue let go of a deploy's build that ended: no other job is held.
    async fn told(&self, job: &Job) -> Result<(), BuildError> {
        if job.kind.is_deploy() {
            Traced(self.jobs).told(&job.id).await?;
        }
        Ok(())
    }

    /// Fails the builds whose last attempt ran out of lease, carries on those that ended earlier with nobody told, and
    /// returns the deployments that ended with them. Each is held until its team is told (`let_go`): the queue hands it
    /// out again. A server's claim comes here only where its look says that there is one of either, of any team, or that a
    /// job of its own waits (`QueueLook::may_give`).
    pub async fn expire(&self) -> Result<Ended, BuildError> {
        let (queue, now) = (Traced(self.jobs), self.clock.now());
        let mut over = queue.expire(now).await?;
        over.extend(queue.untold(now).await?);
        let mut ended = Ended::default();
        // A rebuild that ran out fails nothing: the deployment stands, and the server asks again.
        for job in over.iter().filter(|job| job.kind.only_for().is_none()) {
            self.carry_on(job, &mut ended).await;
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

    /// Ends a deploy that waits with nothing of it built, failed for `why`, as one of `ended`, also while a server holds
    /// its prebuild. Whether it did: another of the team's servers may have taken it since, or its project may be
    /// deleted. A claim that fails after it loses nothing: the queue hands it out again (`expire`).
    pub(crate) async fn refuse(
        &self,
        server: &ServerId,
        job: &Job,
        why: String,
        ended: &mut Ended,
    ) -> Result<bool, BuildError> {
        let (queue, now) = (Traced(self.jobs), self.clock.now());
        let Some(failed) = queue.close(&job.id, server, now, Err(why)).await? else {
            return Ok(false);
        };
        let Some(revision) = self.ended_with(&failed).await? else { return Ok(false) };
        ended.add(&failed, revision);
        Ok(true)
    }

    /// Ends the deployment of a build that ended with nobody told of it, and adds it to `ended`. One that cannot be
    /// ended now holds up no other, and no server's claim: the queue hands it out again.
    pub(crate) async fn carry_on(&self, job: &Job, ended: &mut Ended) {
        match self.ended_with(job).await {
            Ok(Some(revision)) => ended.add(job, revision),
            Ok(None) => {}
            Err(error) => {
                span(job).in_scope(
                    || tracing::warn!(%error, "its deployment is not ended yet: it is tried again"),
                );
            }
        }
    }

    /// The deployment that ended with `job`, as far as the queue alone can say how: failed, or ready, and production's
    /// as its report would have left it (decision 0040). One that is gone, or that ended some other way, has nothing
    /// left to end, and the queue lets go of it. One that was removed is skipped, not built again.
    async fn ended_with(&self, job: &Job) -> Result<Option<Revision>, BuildError> {
        let mut skipped = None;
        if job.kind.is_deploy() && job.lease.state == JobState::Succeeded {
            let stands = self.deployments().get(job.kind.app().0, job.kind.revision()).await?;
            if let Some(building) = stands.filter(|revision| revision.status == RevisionStatus::Building) {
                if building.removed.is_none() {
                    return self.build_again(job).await;
                }
                skipped = Some(REMOVED.to_owned());
            }
        }
        let skips = skipped.is_some();
        let stands = match self.apply(job, skipped, BuildNotes::default(), None).await {
            Ok(reported) => Some(reported.revision),
            Err(BuildError::Deploy(DeployError::UnknownRevision(_) | DeployError::Status(_))) => None,
            Err(error) => return Err(error),
        };
        let ended = stands.filter(|revision| {
            let live = revision.status == RevisionStatus::Ready && job.kind.is_deploy();
            live || skips || revision.status == RevisionStatus::Failed
        });
        if ended.is_none() {
            self.told(job).await?;
        }
        Ok(ended)
    }

    /// Has a build made again whose deployment never heard of its end: the queue knows that it succeeded, and nothing
    /// of what its server found, whether it built the deploy or skipped it included, so nobody can say that it is
    /// ready. Once it may be tried no more it fails, and its deployment with it.
    async fn build_again(&self, job: &Job) -> Result<Option<Revision>, BuildError> {
        let job = Traced(self.jobs).build_again(&job.id, self.clock.now()).await?;
        if job.lease.state == JobState::Queued {
            return Ok(None);
        }
        Ok(Some(self.apply(&job, None, BuildNotes::default(), None).await?.revision))
    }
}
