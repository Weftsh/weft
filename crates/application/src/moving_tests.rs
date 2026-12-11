use std::time::Duration;

use weft_adapter_fakes::{
    ManualClock, MemoryActivity, MemoryDomains, MemoryProjects, MemoryServers, SequentialIds,
};
use weft_domain::{AgentReport, EnvTarget, ProjectId, ProjectSlug, RepoRef, Timestamp};
use weft_testkit::block_on;

use super::*;

struct World {
    team: TeamId,
    servers: MemoryServers,
    projects: MemoryProjects,
    activity: MemoryActivity,
    domains: MemoryDomains,
    ids: SequentialIds,
    clock: ManualClock,
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

impl World {
    fn new() -> Self {
        Self {
            team: TeamId::first(),
            servers: MemoryServers::default(),
            projects: MemoryProjects::default(),
            activity: MemoryActivity::default(),
            domains: MemoryDomains::default(),
            ids: SequentialIds::default(),
            clock: ManualClock::at(1_000_000),
        }
    }

    fn moving(
        &self,
    ) -> Moving<'_, MemoryServers, MemoryProjects, MemoryActivity, MemoryDomains, SequentialIds, ManualClock>
    {
        Moving {
            team: &self.team,
            servers: &self.servers,
            projects: &self.projects,
            activity: &self.activity,
            domains: &self.domains,
            published: false,
            ids: &self.ids,
            clock: &self.clock,
        }
    }

    /// One of the team's servers with `memory_mb`, calling in now.
    fn connected(&self, id: &str, memory_mb: u64) {
        let report = AgentReport::new("0.1.0", Some(memory_mb));
        block_on(self.servers.seen(&server(id), &self.team, &report, self.clock.now())).unwrap();
    }

    /// Project `name`'s production, placed on `on` with 512 MB.
    fn runs(&self, name: &str, on: &str) {
        let project = Project {
            id: ProjectId::parse(name).unwrap(),
            team: self.team.clone(),
            name: ProjectSlug::parse(name).unwrap(),
            repo: RepoRef::parse("acme/shop").unwrap(),
            root: None,
            access: weft_domain::AccessPolicy::default(),
            freeze: weft_domain::FreezePolicy::default(),
            firewall: weft_domain::Firewall::default(),
            production_branch: "main".to_owned(),
            imported_from: None,
            build: Default::default(),
            created_at: self.clock.now(),
        };
        block_on(self.projects.create(project)).unwrap();
        let placement = Placement {
            project: ProjectId::parse(name).unwrap(),
            environment: EnvTarget::Production,
            server: server(on),
            memory_mb: 512,
            placed_at: self.clock.now(),
        };
        block_on(self.servers.place(placement)).unwrap();
    }

    fn drain(&self, id: &str) -> Result<Drained, MoveError> {
        block_on(self.moving().drain(id, "octocat"))
    }

    fn report(&self, from: &str, id: &MoveId, step: MoveStep) -> bool {
        block_on(self.moving().report(&server(from), id, step)).unwrap()
    }

    /// One turn of the loop: whether it changed where an app runs or is going.
    fn step(&self) -> bool {
        block_on(self.moving().step(true)).unwrap()
    }

    fn standing(&self, id: &str) -> Standing {
        let records = block_on(self.servers.list(&self.team)).unwrap();
        records.into_iter().find(|r| r.id.as_str() == id).unwrap().standing
    }

    fn where_is(&self, name: &str) -> String {
        let placements = block_on(self.servers.placements()).unwrap();
        placements.iter().find(|p| p.project.as_str() == name).unwrap().server.to_string()
    }

    fn phase(&self, id: &MoveId) -> MovePhase {
        block_on(self.servers.find_move(id)).unwrap().unwrap().phase
    }

    fn log(&self) -> Vec<String> {
        let entries = block_on(self.activity.recent(&self.team, 20)).unwrap();
        entries.into_iter().rev().map(|e| format!("{}: {} ({})", e.by, e.what, e.why)).collect()
    }
}

/// Three servers: srv_1 runs `docs` and `shop`, srv_2 has the most room, srv_3 some.
fn pool() -> World {
    let world = World::new();
    world.connected("srv_1", 2048);
    world.connected("srv_2", 4096);
    world.connected("srv_3", 2048);
    world.runs("docs", "srv_1");
    world.runs("shop", "srv_1");
    world
}

#[test]
fn a_drain_books_the_first_app_onto_the_server_with_the_most_room() {
    let world = pool();
    let drained = world.drain("srv_1").unwrap();
    assert_eq!((drained.server.as_str(), drained.apps), ("srv_1", 2));
    let booked = drained.moving.unwrap();
    assert_eq!(
        (booked.project.as_str(), booked.to.as_str(), booked.phase, booked.cause),
        ("docs", "srv_2", MovePhase::Booked, MoveCause::Drain)
    );
    assert_eq!(world.standing("srv_1"), Standing::Draining, "it takes no new apps");
    assert_eq!(world.where_is("docs"), "srv_1", "booked, not moved yet");
    assert_eq!(world.log(), ["octocat: moving docs's production from srv_1 to srv_2 (srv_1 is draining)"]);
}

/// A drain never books a production onto a server where a spread of it runs, though that server has the most room
/// (decision 0178): the store would refuse the booking, and the drain would stop on it.
#[test]
fn a_drain_passes_by_a_server_that_runs_a_spread_of_the_app() {
    let world = pool();
    let spread = weft_domain::Spread {
        team: world.team.clone(),
        project: ProjectId::parse("docs").unwrap(),
        server: server("srv_2"),
        memory_mb: 512,
        phase: weft_domain::SpreadPhase::Starting,
        made_at: world.clock.now(),
        left_at: None,
    };
    let cutoff = Timestamp::from_millis(0);
    assert!(block_on(world.servers.spread(spread, cutoff)).unwrap());
    let serve = weft_domain::SpreadEvent::Serve;
    assert!(
        block_on(world.servers.advance_spread(&ProjectId::parse("docs").unwrap(), &server("srv_2"), serve))
            .unwrap()
    );
    let booked = world.drain("srv_1").unwrap().moving.unwrap();
    assert_eq!((booked.project.as_str(), booked.to.as_str()), ("docs", "srv_3"));
}

#[test]
fn a_drain_whose_first_app_fits_nowhere_is_refused_and_leaves_the_server_as_it_was() {
    let world = World::new();
    world.connected("srv_1", 2048);
    world.connected("srv_2", 512);
    world.runs("shop", "srv_1");
    world.runs("blog", "srv_2");
    let refused = world.drain("srv_1").unwrap_err();
    assert!(
        refused
            .to_string()
            .starts_with("shop's production fits on no other server (no server labelled `prod`"),
        "{refused}"
    );
    assert_eq!(world.standing("srv_1"), Standing::Active);
    assert!(block_on(world.servers.moving()).unwrap().is_empty());
}

#[test]
fn a_drain_of_a_server_an_app_is_moving_onto_is_refused_until_it_runs_there() {
    let world = pool();
    world.drain("srv_1").unwrap();
    let refused = world.drain("srv_2").unwrap_err();
    let arriving = MoveError::Arriving { server: "srv_2".to_owned(), app: "docs's production".to_owned() };
    assert_eq!(refused, arriving);
    assert_eq!(world.standing("srv_2"), Standing::Active, "it still takes the app moving onto it");
}

#[test]
fn a_drain_of_a_server_that_runs_nothing_only_stops_it_taking_apps() {
    let world = pool();
    let drained = world.drain("srv_3").unwrap();
    assert_eq!((drained.apps, drained.moving), (0, None));
    assert_eq!(world.standing("srv_3"), Standing::Draining);
    assert_eq!(world.log(), ["octocat: drained srv_3, which runs no apps ()"]);
}

#[test]
fn a_drain_refuses_a_server_of_another_team_or_one_removed() {
    let world = pool();
    let theirs = TeamId::parse("team_b").unwrap();
    let report = AgentReport::new("0.1.0", Some(4096));
    block_on(world.servers.seen(&server("srv_theirs"), &theirs, &report, world.clock.now())).unwrap();
    assert_eq!(world.drain("srv_theirs"), Err(MoveError::NotFound("srv_theirs".to_owned())));
    assert_eq!(world.drain("srv_9"), Err(MoveError::NotFound("srv_9".to_owned())));
    block_on(world.servers.stand(&server("srv_3"), Standing::Active, Standing::Draining, false)).unwrap();
    assert!(block_on(world.servers.retire(&server("srv_3"))).unwrap());
    assert_eq!(world.drain("srv_3"), Err(MoveError::Removed("srv_3".to_owned())));
}

/// Staged by the target, handed over by the server it leaves, running on the target: the placement moved at the
/// hand-over, and the next app is booked once the first runs there, while srv_1 still forwards for it.
#[test]
fn agents_reports_take_a_move_through_to_the_switch_and_the_next_app_follows() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    assert!(world.report("srv_2", &docs, MoveStep::Staged));
    assert_eq!(world.where_is("docs"), "srv_1");
    assert!(world.report("srv_1", &docs, MoveStep::Stopped));
    assert_eq!(world.where_is("docs"), "srv_2", "switched with the hand-over");
    world.step();
    assert_eq!(block_on(world.servers.moving()).unwrap().len(), 1, "srv_2 has not started docs yet");
    assert!(world.report("srv_2", &docs, MoveStep::Running));
    world.step();
    let moving = block_on(world.servers.moving()).unwrap();
    let next = moving.iter().find(|m| m.project.as_str() == "shop").unwrap();
    assert_eq!((next.from.as_str(), next.to.as_str()), ("srv_1", "srv_2"), "srv_2 has the most room still");
    assert_eq!(world.phase(&docs), MovePhase::Started, "srv_1 forwards for docs as it hands shop over");
}

/// Where Weft publishes names, the window waits for them to point at the target, which `Names` records.
#[test]
fn a_move_forwards_until_its_names_have_pointed_at_the_target_for_the_window() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    for (from, step) in
        [("srv_2", MoveStep::Staged), ("srv_1", MoveStep::Stopped), ("srv_2", MoveStep::Running)]
    {
        world.report(from, &docs, step);
    }
    world.clock.advance(Duration::from_secs(30 * 60));
    assert!(world.step(), "docs runs on srv_2, so shop's move is booked");
    assert_eq!(world.phase(&docs), MovePhase::Started, "the names never moved");
    assert!(block_on(world.servers.names_moved(&docs, world.clock.now())).unwrap());
    world.clock.advance(Duration::from_secs(9 * 60));
    assert!(!world.step(), "a turn with nothing to do says so");
    assert_eq!(world.phase(&docs), MovePhase::Started);
    world.clock.advance(Duration::from_secs(60));
    assert!(world.step(), "docs's move ended");
    assert_eq!(world.phase(&docs), MovePhase::Done);
    assert!(
        world.log().contains(
            &"drain: moved docs's production from srv_1 to srv_2 (it runs there, and the names point there)"
                .to_owned()
        )
    );
}

/// Where Weft publishes no names, the window runs from the switch.
#[test]
fn with_no_names_published_the_window_runs_from_the_switch() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    world.report("srv_2", &docs, MoveStep::Staged);
    world.clock.advance(Duration::from_secs(60));
    world.report("srv_1", &docs, MoveStep::Stopped);
    world.clock.advance(Duration::from_secs(30));
    block_on(world.moving().step(false)).unwrap();
    let names_at = block_on(world.servers.find_move(&docs)).unwrap().unwrap().names_at;
    assert_eq!(names_at, Some(Timestamp::from_millis(1_060_000)), "the switch");
    world.report("srv_2", &docs, MoveStep::Running);
    world.clock.advance(Duration::from_secs(9 * 60 + 30));
    block_on(world.moving().step(false)).unwrap();
    assert_eq!(world.phase(&docs), MovePhase::Done);
}

#[test]
fn a_report_counts_only_from_the_server_its_step_is_for() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    assert!(!world.report("srv_1", &docs, MoveStep::Staged), "the target stages it");
    assert!(!world.report("srv_3", &docs, MoveStep::Staged), "srv_3 has nothing to do with it");
    assert!(!world.report("srv_2", &MoveId::parse("mov_9").unwrap(), MoveStep::Staged), "no such move");
    assert!(world.report("srv_2", &docs, MoveStep::Staged));
    assert!(!world.report("srv_2", &docs, MoveStep::Stopped), "the server it leaves hands it over");
    assert!(!world.report("srv_3", &docs, MoveStep::Failed("no".to_owned())));
    assert_eq!(world.where_is("docs"), "srv_1");
    assert!(world.report("srv_1", &docs, MoveStep::Stopped));
    assert!(!world.report("srv_1", &docs, MoveStep::Stopped), "once");
}

#[test]
fn a_move_of_another_team_is_not_this_teams_to_take() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    let theirs = TeamId::parse("team_b").unwrap();
    let elsewhere = Moving { team: &theirs, ..world.moving() };
    assert!(!block_on(elsewhere.report(&server("srv_2"), &docs, MoveStep::Staged)).unwrap());
    assert_eq!(world.phase(&docs), MovePhase::Booked);
}

/// A failed stage cancels the move, the app stays, and the drain stops there: the server takes apps again.
#[test]
fn a_stage_that_fails_leaves_the_app_where_it_was_and_stops_the_drain() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    assert!(world.report("srv_2", &docs, MoveStep::Failed("the repository cannot be read".to_owned())));
    let cancelled = block_on(world.servers.find_move(&docs)).unwrap().unwrap();
    assert_eq!(cancelled.phase, MovePhase::Cancelled);
    assert_eq!(
        cancelled.why.as_deref(),
        Some("srv_2 could not stage its build: the repository cannot be read")
    );
    assert_eq!((world.where_is("docs"), world.standing("srv_1")), ("srv_1".to_owned(), Standing::Active));
    world.step();
    assert!(block_on(world.servers.moving()).unwrap().is_empty(), "nothing is booked again by itself");
    assert_eq!(
        world.log().last().unwrap(),
        "drain: stopped moving docs's production to srv_2: it stays on srv_1 (srv_2 could not stage its build: \
         the repository cannot be read; srv_1 takes apps again)"
    );
    let again = world.drain("srv_1").unwrap().moving.unwrap();
    assert_eq!(
        (again.project.as_str(), again.phase),
        ("docs", MovePhase::Booked),
        "draining it again carries on"
    );
}

#[test]
fn a_move_that_never_switches_in_time_is_cancelled() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    world.report("srv_2", &docs, MoveStep::Staged);
    for _ in 0..3 {
        world.clock.advance(Duration::from_secs(15 * 60));
        world.connected("srv_2", 4096);
    }
    world.step();
    let cancelled = block_on(world.servers.find_move(&docs)).unwrap().unwrap();
    assert_eq!(cancelled.phase, MovePhase::Cancelled);
    assert_eq!(cancelled.why.as_deref(), Some("it did not switch within 45 minutes of its booking"));
    assert!(block_on(world.servers.moving()).unwrap().is_empty(), "the drain stopped: nothing booked again");
    assert_eq!(world.standing("srv_1"), Standing::Active);
}

#[test]
fn a_move_whose_target_stops_calling_in_is_cancelled_before_the_switch() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    world.clock.advance(Duration::from_secs(5 * 60));
    world.connected("srv_1", 2048);
    world.step();
    let cancelled = block_on(world.servers.find_move(&docs)).unwrap().unwrap();
    assert_eq!(
        (cancelled.phase, cancelled.why.as_deref()),
        (MovePhase::Cancelled, Some("srv_2 stopped calling in"))
    );
    assert_eq!(world.where_is("docs"), "srv_1");
    assert!(block_on(world.servers.moving()).unwrap().is_empty(), "the drain stopped: nothing booked again");
}

/// A rebuild for the target that fails is its stage failing; one for any other server or app moves nothing.
#[test]
fn a_rebuild_that_fails_on_the_target_cancels_the_move_it_was_for() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    let failed = |on: &str, project: &str, environment| {
        let project = ProjectId::parse(project).unwrap();
        block_on(world.moving().stage_failed(&server(on), &project, environment, "npm ci failed")).unwrap()
    };
    assert!(!failed("srv_1", "docs", EnvTarget::Production), "srv_1 is the server docs leaves");
    assert!(!failed("srv_2", "docs", EnvTarget::Preview), "docs's previews are not moving");
    assert!(!failed("srv_2", "shop", EnvTarget::Production), "shop is not moving");
    assert_eq!(world.phase(&docs), MovePhase::Booked);
    assert!(failed("srv_2", "docs", EnvTarget::Production));
    let cancelled = block_on(world.servers.find_move(&docs)).unwrap().unwrap();
    assert_eq!(cancelled.why.as_deref(), Some("srv_2 could not stage its build: npm ci failed"));
    assert!(!failed("srv_2", "docs", EnvTarget::Production), "cancelled already");
}

#[path = "lingering_tests.rs"]
mod lingering_forwards;
#[path = "moving_stops_tests.rs"]
mod stops;
#[path = "moving_undrain_tests.rs"]
mod undrain;
#[path = "moving_words_tests.rs"]
mod words;
