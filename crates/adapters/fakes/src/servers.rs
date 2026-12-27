use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use weft_domain::{
    AgentReport, BucketAway, ConnectionKey, EnvTarget, Held, Move, MoveId, NeedsPlan, Placement, ProjectId,
    ServerCap, ServerConnection, ServerId, ServerLabel, ServerRecord, Standing, TeamId, Timestamp,
    without_nul,
};
use weft_ports::{Heartbeat, KeySeen, ServerStore, ServerStoreError};

use crate::lock;
use crate::room::{fits, taken};

/// Servers, their connections, the placements of apps on them, the moves between them (`crate::moves`), each
/// team's edge (`crate::edges`), the DNS-01 challenges servers asked for (`crate::challenges`), productions'
/// spreads (`crate::spreads`), how far each server's install keys have gone (`crate::install_keys`) and its installs over
/// SSH (`crate::ssh_installs`).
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
    /// How far each server's install keys are and the call key bound to it, by both ids (`crate::install_keys`).
    pub(crate) Mutex<BTreeMap<(ServerId, TeamId), weft_domain::call_key::Binding>>,
    /// How often `placements`, `moving` or `spreads` was read: every team's rows at once.
    pub(crate) crate::reads::Reads,
    /// What a test has another control plane commit between two reads (`crate::between`).
    pub(crate) crate::between::Between,
    /// How often one team's servers or its edge were read, and what a test has happen after (`crate::between`).
    pub(crate) crate::between::Looks,
    /// The projects that were deleted, held through every write for a project and before the other locks.
    pub(crate) Mutex<BTreeSet<ProjectId>>,
    /// Each server's installs over SSH, taken after the connections.
    pub(crate) Mutex<crate::ssh_installs::SshInstalls>,
    /// Whether no move can be led (`MemoryServers::fail_leads`).
    pub(crate) std::sync::atomic::AtomicBool,
    /// Where each of Weft's names is published (`crate::published_names`).
    pub(crate) crate::published_names::Published,
    /// The servers Weft's own lines may be taken from (`crate::server_lines`).
    pub(crate) crate::server_lines::Switched,
    /// The teams whose servers cannot be read (`MemoryServers::fail_list`).
    pub(crate) Mutex<BTreeSet<TeamId>>,
    /// The deploy that has the say over each placed app's memory (`crate::figures`), taken after the spreads.
    pub(crate) crate::figures::Says,
    /// Whether no figure can be settled (`MemoryServers::fail_settling`).
    pub(crate) std::sync::atomic::AtomicBool,
    /// How often who has the say was read (`MemoryServers::says_reads`).
    pub(crate) crate::reads::Reads,
);

impl MemoryServers {
    /// Makes every later `list` of `team`'s servers fail (`true`), or work again (`false`).
    pub fn fail_list(&self, team: &TeamId, failing: bool) {
        let mut unread = lock(&self.17);
        if failing {
            unread.insert(team.clone())
        } else {
            unread.remove(team)
        };
    }
}

/// A placement's key, in the order `placements` lists them: by project, then environment by name.
fn key(placement: &Placement) -> (ProjectId, &'static str) {
    (placement.project.clone(), EnvTarget::as_str(placement.environment))
}

impl ServerStore for MemoryServers {
    async fn called(
        &self,
        server: &ServerId,
        team: &TeamId,
        report: &AgentReport,
        now: Timestamp,
    ) -> Result<Heartbeat, ServerStoreError> {
        let mut servers = lock(&self.0);
        let called = if servers.contains_key(server) { Heartbeat::Again } else { Heartbeat::First };
        let record = servers
            .entry(server.clone())
            .or_insert_with(|| ServerRecord::new(server.clone(), team.clone(), report, now));
        if &record.team != team {
            return Ok(Heartbeat::AnotherTeams);
        }
        record.held = Held::after(record, report.address, report.router_key.as_ref(), now);
        record.agent_version = without_nul(report.agent_version.as_str());
        record.last_seen = now;
        record.memory_mb = report.memory_mb;
        record.cpus = report.cpus;
        record.arch = report.arch;
        record.router_key.clone_from(&report.router_key);
        record.router_version.clone_from(&report.router_version);
        record.address = report.address;
        record.updates_itself = report.updates_itself;
        record.router_down = report.router_down;
        record.edge_ready = report.edge_ready;
        record.edge_address = report.edge_address;
        record.builds_ahead = report.builds_ahead;
        record.plain_processes = report.plain_processes;
        record.takes_spreads = report.takes_spreads;
        record.takes_memory = report.takes_memory;
        let since = record.bucket_away.as_ref().map_or(now, |away| away.since);
        record.bucket_away =
            report.bucket_away.clone().map(|why| BucketAway { since, why: without_nul(why) });
        Ok(called)
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<ServerRecord>, ServerStoreError> {
        if lock(&self.17).contains(team) {
            return Err(ServerStoreError::Unavailable("the fake servers were told to fail".to_owned()));
        }
        let theirs = lock(&self.0).values().filter(|s| &s.team == team).cloned().collect();
        Ok(self.looked(theirs))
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

    /// Counts against `cap` the servers it holds itself: those reserved in the team's clouds are in another store here,
    /// where Postgres counts all of them in one step.
    async fn connect(
        &self,
        connection: ServerConnection,
        cap: Option<ServerCap>,
    ) -> Result<Result<(), NeedsPlan>, ServerStoreError> {
        let servers = lock(&self.0);
        let mut connections = lock(&self.1);
        let connected = connections.values().filter(|c| c.team == connection.team).map(|c| &c.id);
        let called = servers.values().filter(|s| s.team == connection.team).map(|s| &s.id);
        let held: BTreeSet<&ServerId> = connected
            .chain(called)
            .filter(|id| servers.get(id).is_none_or(|s| s.standing != Standing::Retired))
            .collect();
        if let Some(Err(why)) = cap.map(|cap| cap.one_more(held.len() as u64)) {
            return Ok(Err(why));
        }
        connections.insert(connection.id.clone(), connection);
        Ok(Ok(()))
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
        if theirs {
            lock(&self.13).remove(server);
        }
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
        from: KeySeen<'_>,
        to: Option<ConnectionKey>,
    ) -> Result<bool, ServerStoreError> {
        let mut connections = lock(&self.1);
        let Some(connection) = connections.get_mut(server).filter(|c| &c.team == team) else {
            return Ok(false);
        };
        match (connection.key.as_ref(), from) {
            (Some(held), KeySeen::Key(seen)) if held.public_key == seen => {}
            (None, KeySeen::NoKey { stamp }) if to.is_some() => {
                (connection.keep_key, connection.key_mark) = (false, stamp);
            }
            (None, KeySeen::NoKey { .. }) => {}
            _ => return Ok(false),
        }
        connection.key = to;
        Ok(true)
    }

    // Every compare-and-set takes the deleted projects' lock where it writes for one, then the servers' lock, then the placements', then the moves', then the spreads', as
    // one transaction would.
    async fn place(&self, placement: Placement) -> Result<Option<Placement>, ServerStoreError> {
        Ok(self.place_if(placement, false))
    }

    async fn place_regardless(&self, placement: Placement) -> Result<Option<Placement>, ServerStoreError> {
        Ok(self.place_if(placement, true))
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

    async fn send_lines(&self, team: &TeamId, server: &ServerId, on: bool) -> Result<bool, ServerStoreError> {
        Ok(crate::server_lines::switch(self, team, server, on))
    }

    async fn sending_lines(&self, team: &TeamId) -> Result<BTreeSet<ServerId>, ServerStoreError> {
        Ok(crate::server_lines::on(self, team))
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
            arch: None,
            address: None,
            standing: Standing::Retired,
            labels: ServerLabel::every(),
            updates_itself: false,
            router_down: false,
            edge_ready: false,
            edge_address: None,
            builds_ahead: false,
            plain_processes: false,
            takes_spreads: false,
            takes_memory: false,
            router_key: None,
            held: Held::default(),
            offline_since: None,
            bucket_away: None,
            router_version: None,
        };
        servers.insert(server.clone(), tombstone);
        Ok(true)
    }

    async fn placements(&self) -> Result<Vec<Placement>, ServerStoreError> {
        self.9.one_more();
        let all = lock(&self.2).values().cloned().collect();
        Ok(self.then_changed(all))
    }

    async fn placements_of(&self, projects: &[ProjectId]) -> Result<Vec<Placement>, ServerStoreError> {
        let some = lock(&self.2).values().filter(|p| projects.contains(&p.project)).cloned().collect();
        Ok(self.then_changed(some))
    }

    async fn placements_in(&self, team: &TeamId) -> Result<Vec<Placement>, ServerStoreError> {
        Ok(self.placed_in(team))
    }
}

impl MemoryServers {
    /// Records `placement` where the app has none, its project was not deleted, its server stands active and, unless
    /// `regardless`, has the room.
    fn place_if(&self, placement: Placement, regardless: bool) -> Option<Placement> {
        let deleted = lock(&self.12);
        if deleted.contains(&placement.project) {
            return None;
        }
        let servers = lock(&self.0);
        let mut placements = lock(&self.2);
        let (moves, spreads) = (lock(&self.3), lock(&self.7));
        if let Some(existing) = placements.get(&key(&placement)) {
            return Some(existing.clone());
        }
        let takes_it = servers.get(&placement.server).is_none_or(|s| {
            let taken = taken(&s.id, &placements, &moves, &spreads);
            s.standing == Standing::Active && (regardless || fits(s, taken, placement.memory_mb))
        });
        takes_it.then(|| {
            placements.insert(key(&placement), placement.clone());
            placement
        })
    }

    /// How often every team's placements, moves or spreads were read at once, which no call a server makes every few
    /// seconds may do (decision 0162).
    pub fn whole_reads(&self) -> usize {
        self.9.so_far()
    }

    /// Forgets where the project's apps are placed, their moves and their spreads, for deleting it (decision
    /// 0193): the memory they reserved on their servers is free again, and nothing is written for it after.
    pub fn forget_project(&self, project: &weft_domain::ProjectId) {
        let mut deleted = lock(&self.12);
        deleted.insert(project.clone());
        lock(&self.2).retain(|(of, _), _| of != project);
        lock(&self.3).retain(|_, moved| &moved.project != project);
        lock(&self.7).retain(|(of, _), _| of != project);
        lock(&self.18).retain(|(of, _), _| of != project);
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::gone_projects;

    use super::*;

    weft_testkit::server_store_contract!((MemoryServers::default(), ()));
    weft_testkit::move_store_contract!((MemoryServers::default(), ()));
    weft_testkit::keyed_servers_contract!((MemoryServers::default(), ()));
    weft_testkit::install_key_store_contract!((MemoryServers::default(), ()));
    weft_testkit::ssh_install_store_contract!((MemoryServers::default(), ()));
    weft_testkit::spread_store_contract!((MemoryServers::default(), ()));
    weft_testkit::figure_store_contract!((MemoryServers::default(), ()));

    #[test]
    fn writes_nothing_for_a_deleted_project() {
        weft_testkit::block_on(async {
            let servers = MemoryServers::default();
            let [shop, blog] = ["prj_shop", "prj_blog"].map(|id| ProjectId::parse(id).unwrap());
            servers.place(gone_projects::placement(&shop)).await.unwrap().unwrap();
            servers.forget_project(&shop);
            gone_projects::writes_nothing_for_a_deleted_project(&servers, &shop, &blog).await;
        });
    }
}
