//! Each team's edge, kept beside the servers in `MemoryServers` and written under the servers' lock, servers first,
//! then edges, as one transaction would; and each team's edge lock, which a waiter is woken for when it is given back.

use std::collections::{BTreeMap, BTreeSet};
use std::future::poll_fn;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::task::{Poll, Waker};

use weft_domain::{EdgeAsked, EdgeRecord, ServerId, ServerRecord, Standing, TeamId, Timestamp};
use weft_ports::{EdgeOfEach, EdgeStore, EdgeWritten, ServerStoreError, TellsOfEdges, Word};

use crate::servers::MemoryServers;
use crate::{MemoryActivity, lock};

/// The edges, by team, what was asked of a provider for one, by team and label, and the teams whose edge lock is held,
/// with whoever waits for one.
#[derive(Debug, Default)]
pub(crate) struct Edges {
    records: Mutex<BTreeMap<TeamId, EdgeRecord>>,
    /// When each team was told that its edge's address is kept, until that edge is forgotten.
    kept_told: Mutex<BTreeMap<TeamId, Timestamp>>,
    asked: Mutex<BTreeMap<(TeamId, String), EdgeAsked>>,
    held: Mutex<(BTreeSet<TeamId>, Vec<Waker>)>,
    unread: Unread,
    /// How often where an address may be routed was written.
    routes_written: AtomicUsize,
}

/// Whether every team's edges, and what every team asked for, cannot be read, or which address was made not kept, and
/// the teams whose own edge does not read back.
#[derive(Debug, Default)]
struct Unread {
    edges: AtomicBool,
    own: Mutex<BTreeSet<TeamId>>,
    asked: AtomicBool,
    made: AtomicBool,
}

/// Refuses as a store that cannot be reached does, where a test says so.
fn readable(unread: &AtomicBool) -> Result<(), ServerStoreError> {
    if unread.load(Ordering::SeqCst) {
        return Err(ServerStoreError::Unavailable("it does not answer".to_owned()));
    }
    Ok(())
}

/// The team's edge lock, held.
#[derive(Debug)]
pub struct HeldEdge(TeamId);

/// The first server named that does not stand active as `team`'s, if any.
fn not_active(
    servers: &BTreeMap<ServerId, ServerRecord>,
    team: &TeamId,
    named: [Option<&ServerId>; 2],
) -> Option<ServerId> {
    named.into_iter().flatten().find_map(|id| {
        let fit = servers.get(id).is_some_and(|s| &s.team == team && s.standing == Standing::Active);
        (!fit).then(|| id.clone())
    })
}

impl MemoryServers {
    /// Makes every later read of every team's edges fail (`true`), or work again (`false`).
    pub fn fail_edges(&self, failing: bool) {
        self.4.unread.edges.store(failing, Ordering::SeqCst);
    }

    /// The same of the addresses asked for.
    pub fn fail_addresses(&self, failing: bool) {
        self.4.unread.asked.store(failing, Ordering::SeqCst);
    }

    /// Makes keeping which address a provider made for what was asked of it fail, or work again.
    pub fn fail_made_addresses(&self, failing: bool) {
        self.4.unread.made.store(failing, Ordering::SeqCst);
    }

    /// Makes `team`'s edge one that does not read back, from now on, which is no other team's failure.
    pub fn fail_edge_of(&self, team: &TeamId) {
        lock(&self.4.unread.own).insert(team.clone());
    }

    /// Every edge reads back again.
    pub fn mend_edges(&self) {
        lock(&self.4.unread.own).clear();
    }

    fn own_edge(&self, team: &TeamId) -> Result<Option<EdgeRecord>, ServerStoreError> {
        if lock(&self.4.unread.own).contains(team) {
            return Err(ServerStoreError::Unavailable("the edge does not read back".to_owned()));
        }
        Ok(lock(&self.4.records).get(team).cloned())
    }

    /// How often `edge_routes` has written.
    pub fn edge_routes_written(&self) -> usize {
        self.4.routes_written.load(Ordering::SeqCst)
    }

    /// `EdgeStore::choose_edge` of a holder and a standby, with `told` in the same step. The word is written once the
    /// change is sure to be made and before anything of it is: one that cannot be written leaves all as it was.
    fn chosen(
        &self,
        team: &TeamId,
        revision: u64,
        [holder, standby]: [Option<&ServerId>; 2],
        told: Option<(&MemoryActivity, &Word)>,
    ) -> Result<EdgeWritten, ServerStoreError> {
        let servers = lock(&self.0);
        let mut records = lock(&self.4.records);
        let Some(record) = records.get_mut(team).filter(|r| r.revision == revision && r.on()) else {
            return Ok(EdgeWritten::Stale);
        };
        if let Some(id) = not_active(&servers, team, [holder, standby]) {
            return Ok(EdgeWritten::NotActive(id));
        }
        if let Some((activity, word)) = told {
            activity.say(word).map_err(ServerStoreError::Unavailable)?;
        }
        record.holder = holder.cloned();
        record.standby = standby.filter(|s| Some(*s) != holder).cloned();
        record.names_left = None;
        record.revision += 1;
        Ok(EdgeWritten::Done(record.clone().into()))
    }

    /// `EdgeStore::end_edge`, with `told` in the same step, as `chosen` writes it.
    fn ended(
        &self,
        team: &TeamId,
        revision: u64,
        at: Timestamp,
        told: Option<(&MemoryActivity, &Word)>,
    ) -> Result<EdgeWritten, ServerStoreError> {
        let mut records = lock(&self.4.records);
        let Some(record) = records.get_mut(team).filter(|r| r.revision == revision) else {
            return Ok(EdgeWritten::Stale);
        };
        if let Some((activity, word)) = told {
            activity.say(word).map_err(ServerStoreError::Unavailable)?;
        }
        record.ending = Some(at);
        record.names_left = None;
        record.revision += 1;
        Ok(EdgeWritten::Done(record.clone().into()))
    }
}

impl EdgeStore for MemoryServers {
    type EdgeLock = HeldEdge;

    async fn edge(&self, team: &TeamId) -> Result<Option<EdgeRecord>, ServerStoreError> {
        self.looked(self.own_edge(team))
    }

    /// Without one that does not read back, as Postgres leaves it out of a list.
    async fn edges(&self) -> Result<Vec<EdgeRecord>, ServerStoreError> {
        readable(&self.4.unread.edges)?;
        let unread = lock(&self.4.unread.own).clone();
        let records = lock(&self.4.records);
        Ok(records.values().filter(|edge| !unread.contains(&edge.team)).cloned().collect())
    }

    /// One read, as Postgres makes it: gone away, it answers for no team.
    async fn edges_of(&self, teams: &[TeamId]) -> Result<EdgeOfEach, ServerStoreError> {
        readable(&self.4.unread.edges)?;
        Ok(teams.iter().map(|team| (team.clone(), self.own_edge(team))).collect())
    }

    async fn start_edge(&self, record: &EdgeRecord) -> Result<EdgeWritten, ServerStoreError> {
        let servers = lock(&self.0);
        let mut records = lock(&self.4.records);
        if records.contains_key(&record.team) {
            return Ok(EdgeWritten::Stale);
        }
        if let Some(id) =
            not_active(&servers, &record.team, [record.holder.as_ref(), record.standby.as_ref()])
        {
            return Ok(EdgeWritten::NotActive(id));
        }
        let started =
            EdgeRecord { revision: 1, ending: None, names_left: None, read_at: None, ..record.clone() };
        records.insert(record.team.clone(), started.clone());
        Ok(EdgeWritten::Done(started.into()))
    }

    async fn choose_edge(
        &self,
        team: &TeamId,
        revision: u64,
        holder: Option<&ServerId>,
        standby: Option<&ServerId>,
    ) -> Result<EdgeWritten, ServerStoreError> {
        self.chosen(team, revision, [holder, standby], None)
    }

    async fn end_edge(
        &self,
        team: &TeamId,
        revision: u64,
        at: Timestamp,
    ) -> Result<EdgeWritten, ServerStoreError> {
        self.ended(team, revision, at, None)
    }

    async fn edge_names_left(&self, edge: &EdgeRecord, at: Timestamp) -> Result<bool, ServerStoreError> {
        let mut records = lock(&self.4.records);
        let read = |r: &&mut EdgeRecord| r.address_id == edge.address_id && r.revision == edge.revision;
        let record = records.get_mut(&edge.team).filter(read);
        let record = record.filter(|r| !r.has_names() && r.names_left.is_none());
        Ok(record.map(|record| record.names_left = Some(at)).is_some())
    }

    async fn edge_made_in(&self, edge: &EdgeRecord, region: &str) -> Result<bool, ServerStoreError> {
        let mut records = lock(&self.4.records);
        let unsaid = |r: &&mut EdgeRecord| r.address_id == edge.address_id && r.region.is_none();
        let record = records.get_mut(&edge.team).filter(unsaid);
        Ok(record.map(|record| record.region = Some(region.to_owned())).is_some())
    }

    async fn edge_routes(
        &self,
        edge: &EdgeRecord,
        routes: &BTreeSet<ServerId>,
        read_at: Option<&ServerId>,
    ) -> Result<bool, ServerStoreError> {
        let mut records = lock(&self.4.records);
        let read = |r: &&mut EdgeRecord| {
            (&r.address_id, r.revision, &r.routes, &r.read_at)
                == (&edge.address_id, edge.revision, &edge.routes, &edge.read_at)
        };
        let Some(record) = records.get_mut(&edge.team).filter(read) else { return Ok(false) };
        record.routes = routes.clone();
        record.read_at = read_at.cloned();
        self.4.routes_written.fetch_add(1, Ordering::SeqCst);
        Ok(true)
    }

    async fn forget_edge(&self, team: &TeamId, revision: u64) -> Result<bool, ServerStoreError> {
        let mut records = lock(&self.4.records);
        if records.get(team).is_none_or(|r| r.revision != revision) {
            return Ok(false);
        }
        lock(&self.4.kept_told).remove(team);
        Ok(records.remove(team).is_some())
    }

    async fn ask_address(&self, asked: &EdgeAsked) -> Result<(), ServerStoreError> {
        if asked.made.is_some() {
            readable(&self.4.unread.made)?;
        }
        let mut all = lock(&self.4.asked);
        all.insert((asked.team.clone(), asked.label.clone()), asked.clone());
        Ok(())
    }

    async fn addresses_asked(&self) -> Result<Vec<EdgeAsked>, ServerStoreError> {
        readable(&self.4.unread.asked)?;
        Ok(lock(&self.4.asked).values().cloned().collect())
    }

    async fn address_settled(&self, asked: &EdgeAsked) -> Result<(), ServerStoreError> {
        lock(&self.4.asked).remove(&(asked.team.clone(), asked.label.clone()));
        Ok(())
    }

    async fn lock_edge(&self, team: &TeamId) -> Result<HeldEdge, ServerStoreError> {
        poll_fn(|cx| {
            let mut held = lock(&self.4.held);
            if held.0.insert(team.clone()) {
                Poll::Ready(())
            } else {
                held.1.push(cx.waker().clone());
                Poll::Pending
            }
        })
        .await;
        Ok(HeldEdge(team.clone()))
    }

    async fn unlock_edge(&self, held: HeldEdge) {
        let waiting = {
            let mut locks = lock(&self.4.held);
            locks.0.remove(&held.0);
            std::mem::take(&mut locks.1)
        };
        waiting.into_iter().for_each(Waker::wake);
    }
}

impl TellsOfEdges<MemoryActivity> for MemoryServers {
    async fn choose_edge_telling(
        &self,
        activity: &MemoryActivity,
        team: &TeamId,
        revision: u64,
        holder: Option<&ServerId>,
        standby: Option<&ServerId>,
        word: &Word,
    ) -> Result<EdgeWritten, ServerStoreError> {
        self.chosen(team, revision, [holder, standby], Some((activity, word)))
    }

    async fn end_edge_telling(
        &self,
        activity: &MemoryActivity,
        team: &TeamId,
        revision: u64,
        at: Timestamp,
        word: &Word,
    ) -> Result<EdgeWritten, ServerStoreError> {
        self.ended(team, revision, at, Some((activity, word)))
    }

    async fn edge_kept_telling(
        &self,
        activity: &MemoryActivity,
        edge: &EdgeRecord,
        at: Timestamp,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        let records = lock(&self.4.records);
        let kept = |r: &&EdgeRecord| {
            (&r.address_id, r.revision) == (&edge.address_id, edge.revision)
                && !r.on()
                && r.names_left.is_none()
        };
        let mut told = lock(&self.4.kept_told);
        if records.get(&edge.team).filter(kept).is_none() || told.contains_key(&edge.team) {
            return Ok(false);
        }
        activity.say(word).map_err(ServerStoreError::Unavailable)?;
        told.insert(edge.team.clone(), at);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn make() -> (MemoryServers, ()) {
        (MemoryServers::default(), ())
    }

    weft_testkit::edge_store_contract!(async make(), weft_testkit::block_on);
    weft_testkit::tells_of_edges_contract!(((MemoryServers::default(), MemoryActivity::default()), ()));

    #[test]
    fn a_second_holder_of_a_teams_lock_waits_until_it_is_given_back() {
        let store = MemoryServers::default();
        let team = TeamId::first();
        let first = weft_testkit::block_on(store.lock_edge(&team)).unwrap();
        let mut second = Box::pin(store.lock_edge(&team));
        let mut cx = std::task::Context::from_waker(Waker::noop());
        assert!(second.as_mut().poll(&mut cx).is_pending(), "held by the first");
        let other = weft_testkit::block_on(store.lock_edge(&TeamId::parse("team_2").unwrap())).unwrap();
        assert!(second.as_mut().poll(&mut cx).is_pending(), "another team's lock is its own");
        weft_testkit::block_on(store.unlock_edge(first));
        assert!(matches!(second.as_mut().poll(&mut cx), Poll::Ready(Ok(_))), "given back");
        weft_testkit::block_on(store.unlock_edge(other));
    }
}
