//! Each team's edge, kept beside the servers in `MemoryServers` and written under the servers' lock, servers first,
//! then edges, as one transaction would; and each team's edge lock, which a waiter is woken for when it is given back.

use std::collections::{BTreeMap, BTreeSet};
use std::future::poll_fn;
use std::sync::Mutex;
use std::task::{Poll, Waker};

use weft_domain::{EdgeAsked, EdgeRecord, ServerId, ServerRecord, Standing, TeamId, Timestamp};
use weft_ports::{EdgeStore, EdgeWritten, ServerStoreError, TellsOfEdges, Word};

use crate::servers::MemoryServers;
use crate::{MemoryActivity, lock};

/// The edges, by team, what was asked of a provider for one, by team and label, and the teams whose edge lock is held,
/// with whoever waits for one.
#[derive(Debug, Default)]
pub(crate) struct Edges {
    records: Mutex<BTreeMap<TeamId, EdgeRecord>>,
    asked: Mutex<BTreeMap<(TeamId, String), EdgeAsked>>,
    held: Mutex<(BTreeSet<TeamId>, Vec<Waker>)>,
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

impl EdgeStore for MemoryServers {
    type EdgeLock = HeldEdge;

    async fn edge(&self, team: &TeamId) -> Result<Option<EdgeRecord>, ServerStoreError> {
        Ok(lock(&self.4.records).get(team).cloned())
    }

    async fn edges(&self) -> Result<Vec<EdgeRecord>, ServerStoreError> {
        Ok(lock(&self.4.records).values().cloned().collect())
    }

    async fn edge_names_left(
        &self,
        team: &TeamId,
        address_id: &str,
        at: Timestamp,
    ) -> Result<bool, ServerStoreError> {
        let mut records = lock(&self.4.records);
        let ending =
            |r: &&mut EdgeRecord| r.address_id == address_id && r.ending.is_some() && r.names_left.is_none();
        let record = records.get_mut(team).filter(ending);
        Ok(record.map(|record| record.names_left = Some(at)).is_some())
    }

    async fn forget_edge(&self, team: &TeamId, revision: u64) -> Result<bool, ServerStoreError> {
        let mut records = lock(&self.4.records);
        if records.get(team).is_none_or(|r| r.revision != revision) {
            return Ok(false);
        }
        Ok(records.remove(team).is_some())
    }

    async fn ask_address(&self, asked: &EdgeAsked) -> Result<(), ServerStoreError> {
        let mut all = lock(&self.4.asked);
        all.insert((asked.team.clone(), asked.label.clone()), asked.clone());
        Ok(())
    }

    async fn addresses_asked(&self) -> Result<Vec<EdgeAsked>, ServerStoreError> {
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
    async fn start_edge(
        &self,
        activity: &MemoryActivity,
        record: &EdgeRecord,
        word: &Word,
    ) -> Result<EdgeWritten, ServerStoreError> {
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
        let started = EdgeRecord { revision: 1, ending: None, names_left: None, ..record.clone() };
        activity.say(word).map_err(ServerStoreError::Unavailable)?;
        records.insert(record.team.clone(), started.clone());
        Ok(EdgeWritten::Done(started))
    }

    async fn choose_edge(
        &self,
        activity: &MemoryActivity,
        team: &TeamId,
        revision: u64,
        holder: Option<&ServerId>,
        standby: Option<&ServerId>,
        word: &Word,
    ) -> Result<EdgeWritten, ServerStoreError> {
        let servers = lock(&self.0);
        let mut records = lock(&self.4.records);
        let Some(record) = records.get_mut(team).filter(|r| r.revision == revision && r.on()) else {
            return Ok(EdgeWritten::Stale);
        };
        if let Some(id) = not_active(&servers, team, [holder, standby]) {
            return Ok(EdgeWritten::NotActive(id));
        }
        activity.say(word).map_err(ServerStoreError::Unavailable)?;
        record.holder = holder.cloned();
        record.standby = standby.filter(|s| Some(*s) != holder).cloned();
        record.revision += 1;
        Ok(EdgeWritten::Done(record.clone()))
    }

    async fn end_edge(
        &self,
        activity: &MemoryActivity,
        team: &TeamId,
        revision: u64,
        at: Timestamp,
        word: &Word,
    ) -> Result<EdgeWritten, ServerStoreError> {
        let mut records = lock(&self.4.records);
        let Some(record) = records.get_mut(team).filter(|r| r.revision == revision) else {
            return Ok(EdgeWritten::Stale);
        };
        activity.say(word).map_err(ServerStoreError::Unavailable)?;
        record.ending = Some(at);
        record.revision += 1;
        Ok(EdgeWritten::Done(record.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn make() -> ((MemoryServers, MemoryActivity), ()) {
        ((MemoryServers::default(), MemoryActivity::default()), ())
    }

    weft_testkit::edge_store_contract!(async make(), weft_testkit::block_on);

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
