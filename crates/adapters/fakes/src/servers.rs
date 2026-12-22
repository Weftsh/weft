use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use weft_domain::{
    AgentReport, BucketAway, ConnectionKey, EnvTarget, Move, MoveId, Placement, ProjectId, ServerConnection,
    ServerId, ServerLabel, ServerRecord, Standing, TeamId, Timestamp,
};
use weft_ports::{ServerStore, ServerStoreError};

use crate::lock;

/// Servers, their connections, the placements of apps on them, the moves between them (`crate::moves`), each
/// team's edge (`crate::edges`), the DNS-01 challenges servers asked for (`crate::challenges`), productions'
/// spreads (`crate::spreads`) and how far each server's install keys have gone (`crate::install_keys`).
#[derive(Debug, Default)]
pub struct MemoryServers(
    pub(crate) Mutex<BTreeMap<ServerId, ServerRecord>>,
    pub(crate) Mutex<BTreeMap<ServerId, ServerConnection>>,
    pub(crate) Mutex<BTreeMap<(ProjectId, &'static str), Placement>>,
    pub(crate) Mutex<BTreeMap<MoveId, Move>>,
    pub(crate) crate::edges::Edges,
    pub(crate) crate::challenges::Held,
    /// The key each server last called in with (`crate::keyed`).
    pub(crate) Mutex<BTreeMap<ServerId, weft_ports::KeyId>>,
    /// Productions' spreads, by project and server (`crate::spreads`).
    pub(crate) Mutex<BTreeMap<(ProjectId, ServerId), weft_domain::Spread>>,
    /// How far each server's install keys have gone and the call key bound to it, by server and team
    /// (`crate::install_keys`).
    pub(crate) Mutex<BTreeMap<(ServerId, TeamId), weft_domain::call_key::Binding>>,
    /// How often `placements`, `moving` or `spreads` was read: every team's rows at once.
    pub(crate) AtomicUsize,
    /// What a test has another control plane commit between two reads (`crate::between`).
    pub(crate) crate::between::Between,
);

/// A placement's key, in the order `placements` lists them: by project, then environment by name.
fn key(placement: &Placement) -> (ProjectId, &'static str) {
    (placement.project.clone(), EnvTarget::as_str(placement.environment))
}

impl ServerStore for MemoryServers {
    async fn seen(
        &self,
        server: &ServerId,
        team: &TeamId,
        report: &AgentReport,
        now: Timestamp,
    ) -> Result<bool, ServerStoreError> {
        let mut servers = lock(&self.0);
        let record = servers
            .entry(server.clone())
            .or_insert_with(|| ServerRecord::new(server.clone(), team.clone(), report, now));
        if &record.team != team {
            return Ok(false);
        }
        record.agent_version.clone_from(&report.agent_version);
        record.last_seen = now;
        record.memory_mb = report.memory_mb;
        record.cpus = report.cpus;
        record.router_key.clone_from(&report.router_key);
        record.router_version.clone_from(&report.router_version);
        record.address = report.address;
        record.updates_itself = report.updates_itself;
        record.router_down = report.router_down;
        record.edge_ready = report.edge_ready;
        record.builds_ahead = report.builds_ahead;
        record.plain_processes = report.plain_processes;
        record.takes_spreads = report.takes_spreads;
        let since = record.bucket_away.as_ref().map_or(now, |away| away.since);
        record.bucket_away = report.bucket_away.clone().map(|why| BucketAway { since, why });
        Ok(true)
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<ServerRecord>, ServerStoreError> {
        Ok(lock(&self.0).values().filter(|s| &s.team == team).cloned().collect())
    }

    async fn fleet(&self, since: Timestamp) -> Result<Vec<ServerRecord>, ServerStoreError> {
        Ok(lock(&self.0)
            .values()
            .filter(|s| s.last_seen >= since && s.standing != Standing::Retired)
            .cloned()
            .collect())
    }

    async fn retired(&self, server: &ServerId) -> Result<bool, ServerStoreError> {
        Ok(lock(&self.0).get(server).is_some_and(|s| s.standing == Standing::Retired))
    }

    async fn team_of(&self, server: &ServerId) -> Result<Option<TeamId>, ServerStoreError> {
        Ok(lock(&self.0).get(server).map(|s| s.team.clone()))
    }

    async fn went_offline(
        &self,
        server: &ServerId,
        cutoff: Timestamp,
    ) -> Result<Option<Timestamp>, ServerStoreError> {
        let mut servers = lock(&self.0);
        let Some(record) = servers.get_mut(server) else { return Ok(None) };
        if record.offline_since.is_some() || record.standing == Standing::Retired || record.last_seen > cutoff
        {
            return Ok(None);
        }
        record.offline_since = Some(record.last_seen);
        Ok(record.offline_since)
    }

    async fn failed(
        &self,
        server: &ServerId,
        last: Timestamp,
    ) -> Result<Option<Timestamp>, ServerStoreError> {
        let mut servers = lock(&self.0);
        let Some(record) = servers.get_mut(server) else { return Ok(None) };
        if record.offline_since.is_some() || record.standing == Standing::Retired {
            return Ok(None);
        }
        record.offline_since = Some(last);
        Ok(record.offline_since)
    }

    async fn came_back(
        &self,
        server: &ServerId,
        cutoff: Timestamp,
    ) -> Result<Option<Timestamp>, ServerStoreError> {
        let mut servers = lock(&self.0);
        let Some(record) = servers.get_mut(server) else { return Ok(None) };
        if record.last_seen <= cutoff || record.offline_since.is_some_and(|since| record.last_seen <= since) {
            return Ok(None);
        }
        Ok(record.offline_since.take())
    }

    async fn connect(&self, connection: ServerConnection) -> Result<(), ServerStoreError> {
        lock(&self.1).insert(connection.id.clone(), connection);
        Ok(())
    }

    async fn connections(&self, team: &TeamId) -> Result<Vec<ServerConnection>, ServerStoreError> {
        Ok(lock(&self.1).values().filter(|c| &c.team == team).cloned().collect())
    }

    async fn connection(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> Result<Option<ServerConnection>, ServerStoreError> {
        Ok(lock(&self.1).get(server).filter(|c| &c.team == team).cloned())
    }

    async fn disconnect(&self, team: &TeamId, server: &ServerId) -> Result<bool, ServerStoreError> {
        let mut connections = lock(&self.1);
        let theirs = connections.get(server).is_some_and(|c| &c.team == team);
        Ok(theirs && connections.remove(server).is_some())
    }

    async fn pin_host_key(&self, server: &ServerId, host_key: &str) -> Result<(), ServerStoreError> {
        if let Some(connection) = lock(&self.1).get_mut(server) {
            connection.host_key = Some(host_key.to_owned());
        }
        Ok(())
    }

    async fn swap_key(
        &self,
        team: &TeamId,
        server: &ServerId,
        from: Option<&str>,
        to: Option<ConnectionKey>,
    ) -> Result<bool, ServerStoreError> {
        let mut connections = lock(&self.1);
        let Some(connection) = connections.get_mut(server).filter(|c| &c.team == team) else {
            return Ok(false);
        };
        if connection.key.as_ref().map(|key| key.public_key.as_str()) != from {
            return Ok(false);
        }
        connection.key = to;
        Ok(true)
    }

    // Every compare-and-set takes the servers' lock, then the placements', then the moves', then the spreads', as
    // one transaction would.
    async fn place(&self, placement: Placement) -> Result<Option<Placement>, ServerStoreError> {
        let servers = lock(&self.0);
        let mut placements = lock(&self.2);
        if let Some(existing) = placements.get(&key(&placement)) {
            return Ok(Some(existing.clone()));
        }
        if servers.get(&placement.server).is_some_and(|s| s.standing != Standing::Active) {
            return Ok(None);
        }
        placements.insert(key(&placement), placement.clone());
        Ok(Some(placement))
    }

    async fn stand(
        &self,
        server: &ServerId,
        from: Standing,
        to: Standing,
        keep_one_active: bool,
    ) -> Result<bool, ServerStoreError> {
        let mut servers = lock(&self.0);
        let mut spreads = lock(&self.7);
        let Some(team) = servers.get(server).map(|s| s.team.clone()) else { return Ok(false) };
        let others_active =
            servers.values().any(|s| &s.id != server && s.team == team && s.standing == Standing::Active);
        let Some(record) = servers.get_mut(server) else { return Ok(false) };
        if record.standing != from || (keep_one_active && !others_active) {
            return Ok(false);
        }
        record.standing = to;
        if from == Standing::Active && to == Standing::Draining {
            crate::spreads::drain(&mut spreads, server);
        }
        Ok(true)
    }

    async fn label(
        &self,
        team: &TeamId,
        server: &ServerId,
        labels: BTreeSet<ServerLabel>,
    ) -> Result<bool, ServerStoreError> {
        let mut servers = lock(&self.0);
        let Some(record) = servers.get_mut(server).filter(|s| &s.team == team) else { return Ok(false) };
        record.labels = labels;
        Ok(true)
    }

    async fn retire(&self, server: &ServerId) -> Result<bool, ServerStoreError> {
        let mut servers = lock(&self.0);
        let placements = lock(&self.2);
        let moves = lock(&self.3);
        let spreads = lock(&self.7);
        let Some(record) = servers.get_mut(server) else { return Ok(false) };
        let moving: Vec<Move> = moves.values().cloned().collect();
        if record.standing != Standing::Draining
            || placements.values().any(|p| &p.server == server)
            || spreads.values().any(|s| &s.server == server)
            || moving.iter().any(|m| m.phase.in_flight() && m.touches(server))
        {
            return Ok(false);
        }
        record.standing = Standing::Retired;
        Ok(true)
    }

    async fn bury(&self, server: &ServerId, team: &TeamId, now: Timestamp) -> Result<bool, ServerStoreError> {
        let mut servers = lock(&self.0);
        if servers.contains_key(server) {
            return Ok(false);
        }
        // Its agent never called: it was last seen at the epoch, so it reads as offline.
        let tombstone = ServerRecord {
            id: server.clone(),
            team: team.clone(),
            agent_version: String::new(),
            first_seen: now,
            last_seen: Timestamp::from_millis(0),
            memory_mb: None,
            cpus: None,
            address: None,
            standing: Standing::Retired,
            labels: ServerLabel::every(),
            updates_itself: false,
            router_down: false,
            edge_ready: false,
            builds_ahead: false,
            plain_processes: false,
            takes_spreads: false,
            router_key: None,
            offline_since: None,
            bucket_away: None,
            router_version: None,
        };
        servers.insert(server.clone(), tombstone);
        Ok(true)
    }

    async fn placements(&self) -> Result<Vec<Placement>, ServerStoreError> {
        self.9.fetch_add(1, Ordering::SeqCst);
        let all = lock(&self.2).values().cloned().collect();
        Ok(self.then_changed(all))
    }

    async fn placements_of(&self, projects: &[ProjectId]) -> Result<Vec<Placement>, ServerStoreError> {
        let some = lock(&self.2).values().filter(|p| projects.contains(&p.project)).cloned().collect();
        Ok(self.then_changed(some))
    }
}

impl MemoryServers {
    /// How often every team's placements, moves or spreads were read at once, which no call a server makes every few
    /// seconds may do (decision 0162).
    pub fn whole_reads(&self) -> usize {
        self.9.load(Ordering::SeqCst)
    }

    /// Forgets where the project's apps are placed, their moves and their spreads, for deleting it (decision
    /// 0193): the memory they reserved on their servers is free again.
    pub fn forget_project(&self, project: &weft_domain::ProjectId) {
        lock(&self.2).retain(|(of, _), _| of != project);
        lock(&self.3).retain(|_, moved| &moved.project != project);
        lock(&self.7).retain(|(of, _), _| of != project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::server_store_contract!((MemoryServers::default(), ()));
    weft_testkit::move_store_contract!((MemoryServers::default(), ()));
    weft_testkit::keyed_servers_contract!((MemoryServers::default(), ()));
    weft_testkit::install_key_store_contract!((MemoryServers::default(), ()));
    weft_testkit::spread_store_contract!((MemoryServers::default(), ()));
}
