use weft_adapter_fakes::{ManualClock, MemoryServers};
use weft_domain::{
    AgentReport, ConnectionKey, JobId, JobKind, Lease, Move, MoveCause, MoveEvent, MoveId, MovePhase,
    NeedsPlan, Placement, RepoRef, RevisionId, ServerCap, ServerConnection, ServerRecord, Spread,
    SpreadEvent, SpreadPhase, Standing, TeamId, Timestamp,
};
use weft_testkit::block_on;

use super::*;

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn team() -> TeamId {
    TeamId::first()
}

fn build(project: &str, branch: &str) -> Job {
    Job {
        id: JobId::parse(&format!("job_{project}_{}", branch.replace('/', "_"))).unwrap(),
        kind: JobKind::Build {
            project: ProjectId::parse(project).unwrap(),
            revision: RevisionId::parse("rev_1").unwrap(),
            repo: RepoRef::parse("acme/shop").unwrap(),
            branch: branch.to_owned(),
            environment: weft_domain::EnvTarget::for_branch(branch, "main"),
            commit: None,
            root: None,
            pushed: false,
            again: None,
            ahead: false,
        },
        lease: Lease::new(3, 10),
        created_at: Timestamp::from_millis(0),
    }
}

fn app(project: &str, environment: EnvTarget) -> (ProjectId, EnvTarget) {
    (ProjectId::parse(project).unwrap(), environment)
}

fn placing<'a, S: ServerStore + MoveStore + SpreadStore>(
    store: &'a S,
    clock: &'a ManualClock,
) -> Placing<'a, S, ManualClock> {
    Placing { servers: store, clock }
}

#[test]
fn places_a_waiting_app_on_the_server_with_the_most_free_memory_and_only_there() {
    let (store, clock) = (MemoryServers::default(), ManualClock::at(0));
    block_on(store.seen(&server("srv_small"), &team(), &AgentReport::new("0.1.0", Some(2048)), clock.now()))
        .unwrap();
    block_on(store.seen(&server("srv_big"), &team(), &AgentReport::new("0.1.0", Some(8192)), clock.now()))
        .unwrap();
    let waiting = [build("prj_1", "main"), build("prj_1", "feature/x")];
    let small = block_on(placing(&store, &clock).apps_for(&server("srv_small"), &team(), &waiting)).unwrap();
    assert!(small.is_empty(), "the bigger server is the better place: {small:?}");
    let big = block_on(placing(&store, &clock).apps_for(&server("srv_big"), &team(), &waiting)).unwrap();
    let both = BTreeSet::from([app("prj_1", EnvTarget::Production), app("prj_1", EnvTarget::Preview)]);
    assert_eq!(big, both);
    let placed: Vec<(String, u64)> =
        block_on(store.placements()).unwrap().iter().map(|p| (p.server.to_string(), p.memory_mb)).collect();
    assert_eq!(placed, [("srv_big".to_owned(), 256), ("srv_big".to_owned(), 512)]);
}

#[test]
fn keeps_building_an_app_where_it_was_placed_when_another_server_has_more_room() {
    let (store, clock) = (MemoryServers::default(), ManualClock::at(0));
    block_on(store.seen(&server("srv_a"), &team(), &AgentReport::new("0.1.0", Some(1024)), clock.now()))
        .unwrap();
    let waiting = [build("prj_1", "main")];
    assert_eq!(
        block_on(placing(&store, &clock).apps_for(&server("srv_a"), &team(), &waiting)).unwrap().len(),
        1
    );
    block_on(store.seen(&server("srv_b"), &team(), &AgentReport::new("0.1.0", Some(65_536)), clock.now()))
        .unwrap();
    assert!(
        block_on(placing(&store, &clock).apps_for(&server("srv_b"), &team(), &waiting)).unwrap().is_empty()
    );
    assert_eq!(
        block_on(placing(&store, &clock).apps_for(&server("srv_a"), &team(), &waiting)).unwrap().len(),
        1
    );
}

/// `Placement.tla`'s `must-fail-teamless`: weighing every team's servers, the loads point at another team's
/// bigger server, which never asks about this team's builds, and the app is never built.
#[test]
fn places_an_app_on_its_own_teams_server_however_much_room_another_teams_has() {
    let (store, clock) = (MemoryServers::default(), ManualClock::at(0));
    block_on(store.seen(&server("srv_ours"), &team(), &AgentReport::new("0.1.0", Some(1024)), clock.now()))
        .unwrap();
    let other = TeamId::parse("team_other").unwrap();
    block_on(store.seen(
        &server("srv_theirs"),
        &other,
        &AgentReport::new("0.1.0", Some(65_536)),
        clock.now(),
    ))
    .unwrap();
    let waiting = [build("prj_1", "main")];
    let planned = block_on(placing(&store, &clock).server_for(
        &team(),
        &ProjectId::parse("prj_1").unwrap(),
        EnvTarget::Production,
    ));
    assert_eq!(planned.unwrap(), Ok(server("srv_ours")), "a dry run says the same");
    let ours = block_on(placing(&store, &clock).apps_for(&server("srv_ours"), &team(), &waiting)).unwrap();
    assert_eq!(ours, BTreeSet::from([app("prj_1", EnvTarget::Production)]));
    let placed: Vec<String> =
        block_on(store.placements()).unwrap().iter().map(|p| p.server.to_string()).collect();
    assert_eq!(placed, ["srv_ours"]);
}

#[test]
fn leaves_an_app_alone_when_no_server_has_room_for_it() {
    let (store, clock) = (MemoryServers::default(), ManualClock::at(0));
    block_on(store.seen(&server("srv_tiny"), &team(), &AgentReport::new("0.1.0", Some(128)), clock.now()))
        .unwrap();
    let mine =
        block_on(placing(&store, &clock).apps_for(&server("srv_tiny"), &team(), &[build("prj_1", "main")]));
    assert!(mine.unwrap().is_empty());
    assert!(block_on(store.placements()).unwrap().is_empty(), "it waits for room, unplaced");
}

/// A server whose read of the placements is stale: another server placed the app after it read them
/// (`Placement.tla`'s race). Everything else is the memory store's.
struct ReadBeforeAnotherPlaced(MemoryServers);

type Connected = Result<Result<(), NeedsPlan>, ServerStoreError>;

impl ServerStore for ReadBeforeAnotherPlaced {
    async fn seen(
        &self,
        s: &ServerId,
        team: &TeamId,
        report: &AgentReport,
        t: Timestamp,
    ) -> Result<bool, ServerStoreError> {
        self.0.seen(s, team, report, t).await
    }
    async fn list(&self, team: &TeamId) -> Result<Vec<ServerRecord>, ServerStoreError> {
        self.0.list(team).await
    }
    async fn fleet(&self, since: Timestamp) -> Result<Vec<ServerRecord>, ServerStoreError> {
        self.0.fleet(since).await
    }
    async fn connect(&self, c: ServerConnection, cap: Option<ServerCap>) -> Connected {
        self.0.connect(c, cap).await
    }
    async fn connections(&self, team: &TeamId) -> Result<Vec<ServerConnection>, ServerStoreError> {
        self.0.connections(team).await
    }
    async fn connection(
        &self,
        team: &TeamId,
        s: &ServerId,
    ) -> Result<Option<ServerConnection>, ServerStoreError> {
        self.0.connection(team, s).await
    }
    async fn disconnect(&self, team: &TeamId, s: &ServerId) -> Result<bool, ServerStoreError> {
        self.0.disconnect(team, s).await
    }
    async fn swap_key(
        &self,
        team: &TeamId,
        s: &ServerId,
        from: Option<&str>,
        to: Option<ConnectionKey>,
    ) -> Result<bool, ServerStoreError> {
        self.0.swap_key(team, s, from, to).await
    }
    async fn pin_host_key(&self, s: &ServerId, k: &str) -> Result<(), ServerStoreError> {
        self.0.pin_host_key(s, k).await
    }
    async fn place(&self, p: Placement) -> Result<Option<Placement>, ServerStoreError> {
        self.0.place(p).await
    }
    async fn stand(&self, s: &ServerId, f: Standing, t: Standing, k: bool) -> Result<bool, ServerStoreError> {
        self.0.stand(s, f, t, k).await
    }
    async fn retire(&self, s: &ServerId) -> Result<bool, ServerStoreError> {
        self.0.retire(s).await
    }
    async fn retired(&self, s: &ServerId) -> Result<bool, ServerStoreError> {
        self.0.retired(s).await
    }
    async fn team_of(&self, s: &ServerId) -> Result<Option<TeamId>, ServerStoreError> {
        self.0.team_of(s).await
    }
    async fn went_offline(&self, s: &ServerId, t: Timestamp) -> Result<Option<Timestamp>, ServerStoreError> {
        self.0.went_offline(s, t).await
    }
    async fn failed(&self, s: &ServerId, last: Timestamp) -> Result<Option<Timestamp>, ServerStoreError> {
        self.0.failed(s, last).await
    }
    async fn came_back(
        &self,
        s: &ServerId,
        cutoff: Timestamp,
    ) -> Result<Option<Timestamp>, ServerStoreError> {
        self.0.came_back(s, cutoff).await
    }
    async fn bury(&self, s: &ServerId, team: &TeamId, now: Timestamp) -> Result<bool, ServerStoreError> {
        self.0.bury(s, team, now).await
    }
    async fn label(
        &self,
        team: &TeamId,
        s: &ServerId,
        l: std::collections::BTreeSet<weft_domain::ServerLabel>,
    ) -> Result<bool, ServerStoreError> {
        self.0.label(team, s, l).await
    }
    async fn placements(&self) -> Result<Vec<Placement>, ServerStoreError> {
        Ok(Vec::new())
    }
}

impl MoveStore for ReadBeforeAnotherPlaced {
    async fn book(&self, booking: Move) -> Result<bool, ServerStoreError> {
        self.0.book(booking).await
    }
    async fn advance(
        &self,
        id: &MoveId,
        event: MoveEvent,
        now: Timestamp,
        why: Option<&str>,
    ) -> Result<bool, ServerStoreError> {
        self.0.advance(id, event, now, why).await
    }
    async fn names_moved(&self, id: &MoveId, at: Timestamp) -> Result<bool, ServerStoreError> {
        self.0.names_moved(id, at).await
    }
    async fn moving(&self) -> Result<Vec<Move>, ServerStoreError> {
        self.0.moving().await
    }
    async fn find_move(&self, id: &MoveId) -> Result<Option<Move>, ServerStoreError> {
        self.0.find_move(id).await
    }
    async fn moves_off(&self, s: &ServerId) -> Result<Vec<Move>, ServerStoreError> {
        self.0.moves_off(s).await
    }
    async fn fail_over(
        &self,
        app: &Placement,
        to: &ServerId,
        cutoff: Timestamp,
        now: Timestamp,
        why: &str,
    ) -> Result<bool, ServerStoreError> {
        self.0.fail_over(app, to, cutoff, now, why).await
    }
}

impl SpreadStore for ReadBeforeAnotherPlaced {
    async fn spread(&self, spread: Spread, cutoff: Timestamp) -> Result<bool, ServerStoreError> {
        self.0.spread(spread, cutoff).await
    }
    async fn advance_spread(
        &self,
        p: &ProjectId,
        s: &ServerId,
        e: SpreadEvent,
    ) -> Result<bool, ServerStoreError> {
        self.0.advance_spread(p, s, e).await
    }
    async fn names_left(&self, p: &ProjectId, s: &ServerId, at: Timestamp) -> Result<bool, ServerStoreError> {
        self.0.names_left(p, s, at).await
    }
    async fn drop_on(&self, s: &ServerId, cutoff: Timestamp) -> Result<u32, ServerStoreError> {
        self.0.drop_on(s, cutoff).await
    }
    async fn spreads(&self) -> Result<Vec<Spread>, ServerStoreError> {
        self.0.spreads().await
    }
}

#[test]
fn builds_nothing_of_an_app_another_server_placed_first() {
    let (store, clock) = (ReadBeforeAnotherPlaced(MemoryServers::default()), ManualClock::at(0));
    let theirs = Placement {
        project: ProjectId::parse("prj_1").unwrap(),
        environment: EnvTarget::Production,
        server: server("srv_other"),
        memory_mb: 512,
        placed_at: clock.now(),
    };
    block_on(store.0.place(theirs.clone())).unwrap();
    let mine =
        block_on(placing(&store, &clock).apps_for(&server("srv_me"), &team(), &[build("prj_1", "main")]))
            .unwrap();
    assert!(mine.is_empty(), "it chose itself from a stale read, but the other placement won");
    assert_eq!(block_on(store.0.placements()).unwrap(), [theirs]);
}

/// A move booked onto a server holds its room from the booking: a new app is not placed into it (decision 0071).
#[test]
fn places_no_new_app_in_the_room_a_booked_move_holds() {
    let (store, clock) = (MemoryServers::default(), ManualClock::at(0));
    for (id, memory_mb) in [("srv_1", 1024), ("srv_2", 1024)] {
        block_on(store.seen(&server(id), &team(), &AgentReport::new("0.1.0", Some(memory_mb)), clock.now()))
            .unwrap();
    }
    let docs = Placement {
        project: ProjectId::parse("docs").unwrap(),
        environment: EnvTarget::Production,
        server: server("srv_1"),
        memory_mb: 1024,
        placed_at: clock.now(),
    };
    block_on(store.place(docs)).unwrap();
    block_on(store.stand(&server("srv_1"), Standing::Active, Standing::Draining, false)).unwrap();
    let booking = Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: team(),
        project: ProjectId::parse("docs").unwrap(),
        environment: EnvTarget::Production,
        from: server("srv_1"),
        to: server("srv_2"),
        memory_mb: 1024,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: clock.now(),
        changed_at: clock.now(),
        names_at: None,
        why: None,
    };
    assert!(block_on(store.book(booking)).unwrap());
    let chosen = block_on(placing(&store, &clock).server_for(
        &team(),
        &ProjectId::parse("prj_1").unwrap(),
        EnvTarget::Production,
    ))
    .unwrap();
    assert!(matches!(chosen, Err(NoPlacement::NotEnoughMemory { .. })), "{chosen:?}");
    let mine =
        block_on(placing(&store, &clock).apps_for(&server("srv_2"), &team(), &[build("prj_1", "main")]))
            .unwrap();
    assert!(mine.is_empty(), "srv_2's room is docs's");
}

/// A spread holds its room on its server from its start, as a placement does: a new app is not placed into it
/// (decision 0178).
#[test]
fn places_no_new_app_in_the_room_a_spread_holds() {
    let (store, clock) = (MemoryServers::default(), ManualClock::at(1_000));
    for (id, memory_mb) in [("srv_1", 512), ("srv_2", 1024)] {
        block_on(store.seen(&server(id), &team(), &AgentReport::new("0.1.0", Some(memory_mb)), clock.now()))
            .unwrap();
    }
    let docs = Placement {
        project: ProjectId::parse("docs").unwrap(),
        environment: EnvTarget::Production,
        server: server("srv_1"),
        memory_mb: 512,
        placed_at: clock.now(),
    };
    block_on(store.place(docs)).unwrap();
    let spread = Spread {
        team: team(),
        project: ProjectId::parse("docs").unwrap(),
        server: server("srv_2"),
        memory_mb: 512,
        phase: SpreadPhase::Starting,
        made_at: clock.now(),
        left_at: None,
    };
    assert!(block_on(store.spread(spread, Timestamp::from_millis(0))).unwrap());
    let project = ProjectId::parse("prj_1").unwrap();
    let chosen =
        block_on(placing(&store, &clock).server_for(&team(), &project, EnvTarget::Production)).unwrap();
    assert_eq!(chosen.unwrap(), server("srv_2"), "512 MB of its 1024 are free");
    let preview =
        block_on(placing(&store, &clock).server_for(&team(), &project, EnvTarget::Preview)).unwrap();
    assert_eq!(preview.unwrap(), server("srv_2"));
    let big = Placement {
        project: ProjectId::parse("big").unwrap(),
        environment: EnvTarget::Production,
        server: server("srv_2"),
        memory_mb: 512,
        placed_at: clock.now(),
    };
    block_on(store.place(big)).unwrap();
    let chosen =
        block_on(placing(&store, &clock).server_for(&team(), &project, EnvTarget::Production)).unwrap();
    assert!(
        matches!(chosen, Err(NoPlacement::NotEnoughMemory { .. })),
        "srv_2's room is the spread's and big's: {chosen:?}"
    );
    let mine =
        block_on(placing(&store, &clock).apps_for(&server("srv_2"), &team(), &[build("prj_1", "main")]))
            .unwrap();
    assert!(mine.is_empty());
}
