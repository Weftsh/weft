use weft_adapter_fakes::{ManualClock, MemoryServers};
use weft_domain::{
    AgentReport, JobKind, Lease, Move, MoveCause, MoveId, MovePhase, Placement, RepoRef, Spread, SpreadPhase,
    Standing,
};
use weft_testkit::block_on;
use weft_testkit::project_store::project as project_of;

use super::*;

#[path = "placing_stale_reads.rs"]
mod stale_reads;
use stale_reads::ReadBeforeAnotherPlaced;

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

impl<S: ServerStore + MoveStore + SpreadStore, C: Clock> Placing<'_, S, C> {
    /// Where the next build of `project`'s `environment` goes, beside everything placed.
    async fn server_for(
        &self,
        team: &TeamId,
        project: &ProjectId,
        environment: EnvTarget,
        at_work: &AtWork,
    ) -> Result<Result<ServerId, NoPlacement>, ServerStoreError> {
        let ours = self.placed_projects().await?;
        Ok(self.where_to(team, &ours).await?.server_for(&(project.clone(), environment), at_work))
    }

    /// The projects of everything placed.
    async fn placed_projects(&self) -> Result<Vec<Project>, ServerStoreError> {
        let placed = self.servers.placements().await?;
        Ok(placed.iter().map(|p| project_of(p.project.as_str(), "team_a", "shop")).collect())
    }

    /// The apps of `waiting` that are `server`'s after one claim, while no server is at work.
    async fn apps_for(
        &self,
        server: &ServerId,
        team: &TeamId,
        waiting: &[Job],
    ) -> Result<BTreeSet<App>, ServerStoreError> {
        self.apps_while(&AtWork::default(), server, team, waiting).await
    }

    async fn apps_while(
        &self,
        at_work: &AtWork,
        server: &ServerId,
        team: &TeamId,
        waiting: &[Job],
    ) -> Result<BTreeSet<App>, ServerStoreError> {
        let Placed { mut here, nowhere } = self.placed(server, &waiting.iter().collect::<Vec<_>>()).await?;
        let ours = self.placed_projects().await?;
        here.extend(self.place_one(server, team, &ours, &nowhere, at_work).await?);
        Ok(here)
    }
}

/// `job`, handed to `to` at 0 for half a minute.
fn leased(mut job: Job, to: &str) -> Job {
    job.lease.claim(&server(to), Timestamp::from_millis(0), std::time::Duration::from_secs(30)).unwrap();
    job
}

/// `Placement.tla`'s `must-fail-busy`: when nobody asks who is at work, the loads point a new app at the server that is
/// building, the free one leaves it to that one, and it is not built until that build ends, if it ever does.
#[test]
fn places_a_new_app_on_a_server_with_nothing_to_do_however_much_room_one_at_work_has() {
    let (store, clock) = (MemoryServers::default(), ManualClock::at(0));
    for (id, memory_mb) in [("srv_big", 8192), ("srv_small", 1024)] {
        block_on(store.seen(&server(id), &team(), &AgentReport::new("0.1.0", Some(memory_mb)), clock.now()))
            .unwrap();
    }
    let building = [leased(build("prj_blog", "main"), "srv_big")];
    let waiting = [build("prj_1", "main")];
    let at_work = |now| AtWork::of(&waiting, &building, &BTreeSet::new(), Timestamp::from_millis(now));
    let project = ProjectId::parse("prj_1").unwrap();
    let planned = |at_work| {
        block_on(placing(&store, &clock).server_for(&team(), &project, EnvTarget::Production, &at_work))
            .unwrap()
    };
    assert_eq!(planned(at_work(0)), Ok(server("srv_small")), "a dry run says the same");
    assert_eq!(planned(at_work(30_000)), Ok(server("srv_big")), "whose lease ran out is not at work");
    assert_eq!(planned(at_work(0).asked_by(&server("srv_big"))), Ok(server("srv_big")), "nor is who asks");
    let small = placing(&store, &clock);
    let given = block_on(small.apps_while(&at_work(0), &server("srv_small"), &team(), &waiting)).unwrap();
    assert_eq!(given, BTreeSet::from([app("prj_1", EnvTarget::Production)]));
}

/// `Placement.tla`'s `must-fail-all`: a server given every new app it may take builds one, and the others are placed
/// behind it, where no free server may build them.
#[test]
fn places_one_new_app_in_one_claim_and_leaves_the_others_for_whichever_server_asks_next() {
    let (store, clock) = (MemoryServers::default(), ManualClock::at(0));
    block_on(store.seen(&server("srv_a"), &team(), &AgentReport::new("0.1.0", Some(8192)), clock.now()))
        .unwrap();
    let waiting = [build("prj_1", "main"), build("prj_2", "main"), build("prj_3", "main")];
    for placed in 1..=3 {
        let apps = block_on(placing(&store, &clock).apps_for(&server("srv_a"), &team(), &waiting)).unwrap();
        assert_eq!(apps.len(), placed, "the oldest first: {apps:?}");
        assert!(apps.contains(&app(&format!("prj_{placed}"), EnvTarget::Production)), "{apps:?}");
        assert_eq!(block_on(store.placements()).unwrap().len(), placed);
    }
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
    let one = block_on(placing(&store, &clock).apps_for(&server("srv_big"), &team(), &waiting)).unwrap();
    assert_eq!(one, BTreeSet::from([app("prj_1", EnvTarget::Production)]), "one new app for each claim");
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
        &AtWork::default(),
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
        let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(memory_mb)) };
        block_on(store.seen(&server(id), &team(), &report, clock.now())).unwrap();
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
        led_at: None,
        why: None,
    };
    assert!(block_on(store.book(booking)).unwrap());
    let chosen = block_on(placing(&store, &clock).server_for(
        &team(),
        &ProjectId::parse("prj_1").unwrap(),
        EnvTarget::Production,
        &AtWork::default(),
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
    let chosen = block_on(placing(&store, &clock).server_for(
        &team(),
        &project,
        EnvTarget::Production,
        &AtWork::default(),
    ))
    .unwrap();
    assert_eq!(chosen.unwrap(), server("srv_2"), "512 MB of its 1024 are free");
    let preview = block_on(placing(&store, &clock).server_for(
        &team(),
        &project,
        EnvTarget::Preview,
        &AtWork::default(),
    ))
    .unwrap();
    assert_eq!(preview.unwrap(), server("srv_2"));
    let big = Placement {
        project: ProjectId::parse("big").unwrap(),
        environment: EnvTarget::Production,
        server: server("srv_2"),
        memory_mb: 512,
        placed_at: clock.now(),
    };
    block_on(store.place(big)).unwrap();
    let chosen = block_on(placing(&store, &clock).server_for(
        &team(),
        &project,
        EnvTarget::Production,
        &AtWork::default(),
    ))
    .unwrap();
    assert!(
        matches!(chosen, Err(NoPlacement::NotEnoughMemory { .. })),
        "srv_2's room is the spread's and big's: {chosen:?}"
    );
    let mine =
        block_on(placing(&store, &clock).apps_for(&server("srv_2"), &team(), &[build("prj_1", "main")]))
            .unwrap();
    assert!(mine.is_empty());
}
