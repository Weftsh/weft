//! An idle server builds a deploy whose app's server is at work on another job (decision 0094,
//! `specs/tla/BuildServers.tla`). A server at work asks for nothing, so here it is the idle one that queues the prebuild,
//! as it asks for work and finds none of its own. The app stays where it is: its server takes the build from the team's
//! bucket.

use weft_domain::{Job, Prebuild, ProjectId, ServerId, ServerRecord, builds_for_others, may_build_for_busy};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore};

use crate::builds::{BuildError, Builds};
use crate::free_gate::PlanGate;
use crate::offers::Offer;
use crate::placing::{AtWork, app_of, is_of};
use crate::prebuilds::projects_of;
use crate::traced_jobs::Traced;
use crate::turns::Turn;

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
    G: PlanGate,
> Builds<'_, Q, D, S, I, C, G>
{
    /// The prebuild of the oldest deploy the server that asks may build for one of `records` that is at work
    /// (`may_build_for_busy`), claimed for it: there was nothing else for it. An app with no server is nobody's to build
    /// ahead, and one with nothing routed yet that is moving is left to the server it moves to.
    pub(crate) async fn help(
        &self,
        offer: &Offer<'_>,
        projects: &[ProjectId],
        records: &[ServerRecord],
        bucket: bool,
    ) -> Result<Option<Job>, BuildError> {
        let now = self.clock.now();
        let asking = records.iter().find(|r| &r.id == offer.server && builds_for_others(r, now));
        let Some(asking) = asking.filter(|_| bucket) else { return Ok(None) };
        let deploys: Vec<&Job> = offer.waiting.iter().filter(|job| job.kind.is_deploy()).collect();
        if deploys.is_empty() || offer.leased.is_empty() {
            return Ok(None);
        }
        let at_work = AtWork::of(offer.waiting, offer.leased, &offer.ahead.held, now).asked_by(offer.server);
        let moving = self.servers.moving_in(&asking.team).await?;
        let placements = self.servers.placements_of(&projects_of(&deploys)).await?;
        let on = |job: &Job| {
            let placed = placements.iter().find(|placement| is_of(placement, &app_of(job)))?;
            records.iter().find(|record| record.id == placed.server)
        };
        let may = |job: &&Job| {
            on(job).is_some_and(|on| may_build_for_busy(asking, on, bucket, at_work.holds(&on.id), now))
        };
        let deploys: Vec<&Job> = deploys.into_iter().filter(may).collect();
        let prebuilds = self.prebuilds_of(&deploys).await?;
        let turns = self.turns(&deploys).await?;
        for deploy in deploys {
            // Its server was started again and went on to a newer one: this one waits for it.
            let app = app_of(deploy);
            if offer.leased.iter().any(|job| job.kind.is_deploy() && app_of(job) == app) {
                continue;
            }
            if !matches!(prebuilds.get(deploy.kind.revision()), None | Some(Prebuild::Queued)) {
                continue;
            }
            let goes_to = self.server_if_known(deploy, &placements, &moving).await?;
            if goes_to.as_ref() != on(deploy).map(|on| &on.id)
                || turns.of(deploy.kind.revision()) != Turn::First
            {
                continue;
            }
            // Nothing asks this of a prebuild once it is taken (`settle`).
            if self.is_removed(deploy).await? {
                continue;
            }
            let (prebuild, _) = self.queue_ahead(deploy).await?;
            let claimed = Traced(self.jobs)
                .claim(offer.server, projects, now, self.policy.lease, &|job| job.id == prebuild.id)
                .await?;
            // None when another server took it, or its deploy's own job, in the same moment.
            if claimed.is_some() {
                return Ok(claimed);
            }
        }
        Ok(None)
    }

    /// Whether one of `records` may build for `server` now that it has gone to work.
    pub(crate) fn has_a_helper(&self, server: &ServerId, records: &[ServerRecord], bucket: bool) -> bool {
        let now = self.clock.now();
        let on_record = records.iter().find(|record| &record.id == server);
        on_record
            .is_some_and(|busy| records.iter().any(|idle| may_build_for_busy(idle, busy, bucket, true, now)))
    }
}

#[cfg(test)]
#[path = "helping_tests.rs"]
mod tests;
