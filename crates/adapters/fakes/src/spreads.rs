//! Productions' spreads across a team's servers (decision 0178), kept beside the placements and moves in
//! `MemoryServers` and changed by the pool's steps (`crate::pool`).

use weft_domain::{ProjectId, ServerId, Spread, SpreadEvent, SpreadPhase, Timestamp};
use weft_ports::{PoolStep, ServerStoreError, SpreadStore};

use crate::lock;
use crate::pool::Spreads;
use crate::servers::MemoryServers;

/// The spreads `asked` takes, oldest first.
fn oldest_first(spreads: &Spreads, asked: impl Fn(&Spread) -> bool) -> Vec<Spread> {
    let mut some: Vec<Spread> = spreads.values().filter(|spread| asked(spread)).cloned().collect();
    some.sort_by(|a, b| {
        a.made_at
            .cmp(&b.made_at)
            .then_with(|| a.project.cmp(&b.project))
            .then_with(|| a.server.cmp(&b.server))
    });
    some
}

impl SpreadStore for MemoryServers {
    async fn spread(&self, spread: Spread, cutoff: Timestamp) -> Result<bool, ServerStoreError> {
        Ok(self.untold(PoolStep::Spread { spread: &spread, cutoff })?.is_some())
    }

    async fn advance_spread(
        &self,
        project: &ProjectId,
        server: &ServerId,
        event: SpreadEvent,
    ) -> Result<bool, ServerStoreError> {
        Ok(self.untold(PoolStep::AdvanceSpread { project, server, event })?.is_some())
    }

    async fn names_left(
        &self,
        project: &ProjectId,
        server: &ServerId,
        at: Timestamp,
    ) -> Result<bool, ServerStoreError> {
        let mut spreads = lock(&self.7);
        let leaving = spreads
            .get_mut(&(project.clone(), server.clone()))
            .filter(|s| s.phase == SpreadPhase::Leaving && s.left_at.is_none());
        let Some(spread) = leaving else { return Ok(false) };
        spread.left_at = Some(at);
        Ok(true)
    }

    async fn drop_on(&self, server: &ServerId, cutoff: Timestamp) -> Result<u32, ServerStoreError> {
        let dropped = self.untold(PoolStep::DropOn { server, cutoff })?.unwrap_or_default().dropped;
        Ok(u32::try_from(dropped.len()).unwrap_or(u32::MAX))
    }

    async fn spreads(&self) -> Result<Vec<Spread>, ServerStoreError> {
        self.9.one_more();
        let all = oldest_first(&lock(&self.7), |_| true);
        Ok(self.then_changed(all))
    }

    async fn spreads_of(&self, projects: &[ProjectId]) -> Result<Vec<Spread>, ServerStoreError> {
        let some = oldest_first(&lock(&self.7), |spread| projects.contains(&spread.project));
        Ok(self.then_changed(some))
    }
}
