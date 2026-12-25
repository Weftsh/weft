//! The memory figure a deploy takes as it is handed to its app's server (decision 0257): `Hand` in
//! `specs/tla/AppMemory.tla`. The store gives it in a step of its own, just before the queue's claim and only for the
//! deploy that claim is about to take. A control plane that stops between the two leaves the deploy waiting, as a lease
//! that lapses does (`Lapse`), and the next ask takes the step again, with what the project says by then.

use weft_domain::{Job, Project, RevisionStatus, Wants};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore};

use crate::builds::{BuildError, Builds};
use crate::free_gate::PlanGate;
use crate::offers::Offer;
use crate::placing::{Figures, app_of, ids_of};
use crate::traced_jobs::Traced;

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
    G: PlanGate,
> Builds<'_, Q, D, S, I, C, G>
{
    /// `next`, what `offer` says the server may be handed first, claimed for it: a deploy with the figure its project,
    /// one of `ours`, says now. None when its server has no room for that, or the job was not there to take any more:
    /// `offer` passes over it from then on.
    pub(crate) async fn take(
        &self,
        offer: &mut Offer<'_>,
        next: &Job,
        ours: &[Project],
    ) -> Result<Option<Job>, BuildError> {
        let mut claimed = None;
        if self.has_its_figure(offer, next, ours).await? {
            // That job and no other: a deploy that came to wait since has not been given its figure.
            claimed = Traced(self.jobs)
                .claim(offer.server, &ids_of(ours), self.clock.now(), self.policy.lease, &|job| {
                    job.id == next.id
                })
                .await?;
        }
        match &claimed {
            Some(job) => offer.closed.insert(job.id.clone()),
            None => offer.passed.insert(next.id.clone()),
        };
        Ok(claimed)
    }

    /// Whether `job` may be claimed as far as memory goes. A deploy is given its figure here, unless `settle` will close
    /// it with no work: that one takes no memory, and waits for none.
    async fn has_its_figure(
        &self,
        offer: &Offer<'_>,
        job: &Job,
        ours: &[Project],
    ) -> Result<bool, BuildError> {
        if !job.kind.is_deploy() || offer.ahead.failed.contains_key(&job.id) {
            return Ok(true);
        }
        let (project, environment) = app_of(job);
        let deploy = self.deployments().find(&project, job.kind.revision()).await?;
        if deploy.status != RevisionStatus::Building || deploy.removed.is_some() {
            return Ok(true);
        }
        let wants = Wants {
            figures: Figures::of(ours).said_by(&project),
            project,
            environment,
            server: offer.server.clone(),
            deploy: deploy.id,
            made_at: deploy.created_at,
        };
        Ok(self.servers.hand_memory(&wants).await?.is_ok())
    }
}
