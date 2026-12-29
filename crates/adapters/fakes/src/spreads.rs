//! Productions' spreads across a team's servers (decision 0178), kept beside the placements and moves in
//! `MemoryServers` and changed under the same locks, servers first, then placements, then moves, then spreads, as
//! one transaction would.

use std::collections::BTreeMap;

use weft_domain::{
    EnvTarget, ProjectId, ServerId, ServerRecord, Spread, SpreadEvent, SpreadMemory, SpreadPhase, SpreadStep,
    TeamId, Timestamp,
};
use weft_ports::{ServerStoreError, SpreadStore};

use crate::lock;
use crate::servers::MemoryServers;

/// By project and server.
pub(crate) type Spreads = BTreeMap<(ProjectId, ServerId), Spread>;

/// What a drain does to the spreads on `server`: a starting one ends at once, a serving one leaves.
pub(crate) fn drain(spreads: &mut Spreads, server: &ServerId) {
    spreads.retain(|_, s| !(&s.server == server && s.phase == SpreadPhase::Starting));
    for spread in spreads.values_mut().filter(|s| &s.server == server && s.phase == SpreadPhase::Serving) {
        spread.phase = SpreadPhase::Leaving;
        spread.left_at = None;
    }
}

/// The spreads that start or serve of the app of `key`, as a deploy of it changes them, `taken` saying what is taken on a
/// server. A preview has none.
pub(crate) fn counting(
    spreads: &Spreads,
    (project, environment): &(ProjectId, &'static str),
    servers: &BTreeMap<ServerId, ServerRecord>,
    taken: impl Fn(&ServerId) -> u64,
) -> Vec<SpreadMemory> {
    let production = *environment == EnvTarget::Production.as_str();
    let its = spreads.values().filter(|s| production && &s.project == project);
    let counts = its.filter(|s| matches!(s.phase, SpreadPhase::Starting | SpreadPhase::Serving));
    let memory = counts.map(|spread| {
        let on = servers.get(&spread.server);
        SpreadMemory {
            server: spread.server.clone(),
            serves: spread.phase == SpreadPhase::Serving,
            aside_mb: spread.memory_mb,
            takes_memory: on.is_some_and(|server| server.takes_memory),
            free_mb: on.and_then(|s| s.memory_mb).map(|all| all.saturating_sub(taken(&spread.server))),
        }
    });
    memory.collect()
}

/// Does what a deploy changes of `project`'s spreads.
pub(crate) fn take(spreads: &mut Spreads, project: &ProjectId, steps: &[SpreadStep]) {
    for step in steps {
        let (SpreadStep::Gets { server, .. } | SpreadStep::Ends { server, .. }) = step;
        let key = (project.clone(), server.clone());
        match (step, spreads.get_mut(&key)) {
            (SpreadStep::Gets { memory_mb, .. }, Some(spread)) => spread.memory_mb = *memory_mb,
            (SpreadStep::Ends { served: true, .. }, Some(spread)) => {
                spread.phase = SpreadPhase::Leaving;
                spread.left_at = None;
            }
            (SpreadStep::Ends { served: false, .. }, _) => drop(spreads.remove(&key)),
            (_, None) => {}
        }
    }
}

/// The spreads `asked` takes, oldest first.
pub(crate) fn oldest_first(spreads: &Spreads, asked: impl Fn(&Spread) -> bool) -> Vec<Spread> {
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
        self.begun(spread, cutoff, None)
    }

    async fn advance_spread(
        &self,
        project: &ProjectId,
        server: &ServerId,
        event: SpreadEvent,
    ) -> Result<bool, ServerStoreError> {
        Ok(self.advanced(project, server, event, None)?.is_some())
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
        let ended = self.dropped(server, cutoff, None)?;
        Ok(u32::try_from(ended.len()).unwrap_or(u32::MAX))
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

    async fn spreads_in(&self, team: &TeamId) -> Result<Vec<Spread>, ServerStoreError> {
        let theirs = oldest_first(&lock(&self.7), |spread| &spread.team == team);
        Ok(self.then_changed(theirs))
    }
}
