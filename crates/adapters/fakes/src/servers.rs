use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use weft_domain::marketplace::MarketplaceName;
use weft_domain::{
    AgentReport, BucketAway, ConnectionKey, EnvTarget, Held, Move, MoveCause, MoveId, NeedsPlan, Placement,
    ProjectId, ServerCap, ServerConnection, ServerId, ServerLabel, ServerRecord, Standing, TeamId, Timestamp,
    without_nul,
};
use weft_ports::{Heartbeat, KeySeen, ServerStore, ServerStoreError};

use crate::lock;
use crate::room::{fits, taken, with_services};

/// Servers, their connections, the placements of apps on them, the moves between them (`crate::moves`), each
/// team's edge (`crate::edges`), the DNS-01 challenges servers asked for (`crate::challenges`), productions'
/// spreads (`crate::spreads`), how far each server's install keys have gone (`crate::install_keys`) and its installs over
/// SSH (`crate::ssh_installs`).
#[derive(Debug, Default)]
pub struct MemoryServers(
    pub(crate) Arc<Mutex<BTreeMap<ServerId, ServerRecord>>>,
    pub(crate) Mutex<BTreeMap<ServerId, ServerConnection>>,
    pub(crate) Arc<Mutex<BTreeMap<(ProjectId, &'static str), Placement>>>,
    pub(crate) Arc<Mutex<BTreeMap<MoveId, Move>>>,
    pub(crate) crate::edges::Edges,
    pub(crate) crate::challenges::Held,
    /// The key each server last called in with (`crate::keyed`).
    pub(crate) Mutex<BTreeMap<ServerId, weft_ports::KeyId>>,
    /// Productions' spreads, by project and server (`crate::spreads`).
    pub(crate) Arc<Mutex<BTreeMap<(ProjectId, ServerId), weft_domain::Spread>>>,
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
    /// The teams whose servers cannot be read (`crate::servers_unread`).
    pub(crate) Mutex<BTreeSet<TeamId>>,
    /// The deploy that has the say over each placed app's memory (`crate::figures`), taken after the spreads.
    pub(crate) crate::figures::Says,
    /// Whether no figure can be settled (`MemoryServers::fail_settling`).
    pub(crate) std::sync::atomic::AtomicBool,
    /// How often who has the say was read (`MemoryServers::says_reads`).
    pub(crate) crate::reads::Reads,
    /// The activity log kept in the same store (`MemoryServers::beside`), taken last.
    pub(crate) crate::figures::LogBeside,
    /// Who drains each draining server (`crate::standing`), taken after the spreads.
    pub(crate) Mutex<BTreeMap<ServerId, MoveCause>>,
    /// Whose figures do not read back (`MemoryServers::unread_figures`).
    pub(crate) crate::figures::Unread,
    /// How many moves and spreads that nobody can read hold each server (`MemoryServers::left_unread`).
    pub(crate) Mutex<BTreeMap<ServerId, u32>>,
    /// The marketplace services a `MemoryMarketplace` made beside these keeps (`crate::room`), taken after the spreads.
    pub(crate) Arc<Mutex<crate::room::Services>>,
    /// The deleted services each server has yet to remove (`crate::marketplace_gone`), taken after the services.
    pub(crate) Arc<Mutex<crate::marketplace_gone::Gone>>,
    /// The teams whose connections cannot be read (`crate::servers_unread`).
    pub(crate) Mutex<BTreeSet<TeamId>>,
);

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
        record.runs_services = report.runs_services;
        let since = record.bucket_away.as_ref().map_or(now, |away| away.since);
        record.bucket_away =
            report.bucket_away.clone().map(|why| BucketAway { since, why: without_nul(why) });
        Ok(called)
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<ServerRecord>, ServerStoreError> {
        self.read_of(Some(team))?;
        Ok(self.looked(self.records(|s| &s.team == team)))
    }

    async fn fleet(&self, since: Timestamp) -> Result<Vec<ServerRecord>, ServerStoreError> {
        Ok(self.records(|s| s.last_seen >= since && s.standing != Standing::Retired))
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
        self.connections_of(team)?;
        Ok(lock(&self.1).values().filter(|c| &c.team == team).cloned().collect())
    }

    async fn connection(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> Result<Option<ServerConnection>, ServerStoreError> {
        self.connections_of(team)?;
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
        autoscaler: bool,
    ) -> Result<bool, ServerStoreError> {
        self.stands(server, from, to, autoscaler, None)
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
            || lock(&self.25).values().any(|s| s.server.as_ref() == Some(server))
        {
            return Ok(false);
        }
        record.standing = Standing::Retired;
        lock(&self.26).retain(|_, (_, on)| on != server);
        Ok(true)
    }

    async fn bury(&self, server: &ServerId, team: &TeamId, now: Timestamp) -> Result<bool, ServerStoreError> {
        self.buries(server, team, now, None)
    }

    async fn placements(&self) -> Result<Vec<Placement>, ServerStoreError> {
        self.9.one_more();
        let all = lock(&self.2).values().cloned().collect();
        Ok(self.then_changed(all))
    }

    async fn placements_of(&self, projects: &[ProjectId]) -> Result<Vec<Placement>, ServerStoreError> {
        self.read_of(None)?;
        let some = lock(&self.2).values().filter(|p| projects.contains(&p.project)).cloned().collect();
        Ok(self.then_changed(some))
    }

    async fn placements_in(&self, team: &TeamId) -> Result<Vec<Placement>, ServerStoreError> {
        Ok(self.placed_in(team))
    }

    async fn services_on(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> Result<Vec<MarketplaceName>, ServerStoreError> {
        let services = lock(&self.25);
        let there = services.values().filter(|s| &s.team == team && s.server.as_ref() == Some(server));
        Ok(there.map(|s| s.name.clone()).collect())
    }
}

impl MemoryServers {
    /// The servers that are `wanted`, by id, each with what the marketplace services on it hold.
    fn records(&self, wanted: impl Fn(&ServerRecord) -> bool) -> Vec<ServerRecord> {
        let (servers, services) = (lock(&self.0), lock(&self.25));
        servers.values().filter(|s| wanted(s)).map(|s| with_services(s, &services)).collect()
    }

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
            let taken = taken(&s.id, &placements, &moves, &spreads, &lock(&self.25));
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
