//! A move for memory (decision 0257) empties no server: it neither says who drains the one its app leaves, nor stops a
//! drain of it when it is cancelled, and the autoscaler begins none meanwhile. Nothing books one yet, so each is booked
//! here as the store takes it.

use std::time::Duration;

use weft_domain::CustomDomain;
use weft_ports::DomainStore;

use super::*;

const SWITCHES: [(&str, MoveStep); 3] =
    [("srv_2", MoveStep::Staged), ("srv_1", MoveStep::Stopped), ("srv_2", MoveStep::Running)];

/// srv_1 running `apps`, and srv_2 with the most room, whose agents take figures.
fn running(apps: &[&str]) -> World {
    let world = World::new();
    call_in(&world);
    for app in apps {
        world.runs(app, "srv_1");
    }
    world
}

fn call_in(world: &World) {
    for (id, memory_mb) in [("srv_1", 4096), ("srv_2", 16384)] {
        let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(memory_mb)) };
        block_on(world.servers.seen(&server(id), &world.team, &report, world.clock.now())).unwrap();
    }
}

/// `app`'s production leaves srv_1 for 2048 MB on srv_2.
fn for_memory(app: &str, at: Timestamp) -> Move {
    Move {
        id: MoveId::parse(&format!("mov_memory_{app}")).unwrap(),
        team: TeamId::first(),
        project: ProjectId::parse(app).unwrap(),
        environment: EnvTarget::Production,
        from: server("srv_1"),
        to: server("srv_2"),
        memory_mb: 2048,
        phase: MovePhase::Booked,
        cause: MoveCause::Memory,
        booked_at: at,
        changed_at: at,
        names_at: None,
        led_at: None,
        why: None,
    }
}

impl World {
    fn leaves_for_memory(&self, app: &str) -> MoveId {
        let moving = for_memory(app, self.clock.now());
        assert!(block_on(self.servers.book(moving.clone())).unwrap());
        moving.id
    }

    fn pins(&self, app: &str) {
        let apex = CustomDomain::parse(&format!("{app}.example"), &[]).unwrap();
        block_on(self.domains.add(&ProjectId::parse(app).unwrap(), &apex)).unwrap();
    }

    /// Move `id` goes through to its app running on srv_2.
    fn switches(&self, id: &MoveId) {
        for (from, step) in SWITCHES {
            assert!(self.report(from, id, step));
        }
    }

    fn autoscaler_drains(&self) -> Option<Move> {
        let (cause, builds) = (MoveCause::Autoscaler, self.builds());
        block_on(self.moving().drain_for("srv_1", cause, "autoscaler", &builds)).unwrap().moving
    }

    /// The move that holds up srv_1 now: its app, and who asked for it.
    fn leaving(&self) -> Option<(String, MoveCause)> {
        let moving = block_on(self.servers.moving()).unwrap();
        moving.iter().find(|m| m.phase.under_way()).map(|m| (m.project.to_string(), m.cause))
    }
}

#[test]
fn a_drain_begun_while_an_app_leaves_for_memory_is_the_persons_who_began_it() {
    let world = running(&["docs", "shop"]);
    world.pins("shop");
    let docs = world.leaves_for_memory("docs");
    assert_eq!(world.drain("srv_1").unwrap().moving, None, "one app leaves at a time");
    world.switches(&docs);
    assert!(world.step());
    assert_eq!(world.leaving(), Some(("shop".to_owned(), MoveCause::Drain)), "its domain keeps it from none");
    let said = world.log().last().unwrap().clone();
    assert!(said.starts_with("drain: moving shop's production from srv_1 to srv_2"), "{said}");
}

#[test]
fn the_autoscalers_drain_stays_its_own_after_an_app_has_left_for_memory() {
    let world = running(&["blog", "docs", "shop", "wiki"]);
    world.pins("wiki");
    let blog = world.autoscaler_drains().expect("blog moves first").id;
    world.switches(&blog);
    let docs = world.leaves_for_memory("docs");
    world.switches(&docs);
    assert!(world.step());
    assert_eq!(world.leaving(), Some(("shop".to_owned(), MoveCause::Autoscaler)));
    let shop = block_on(world.servers.moving()).unwrap().into_iter().find(|m| m.phase.under_way()).unwrap();
    world.switches(&shop.id);
    assert!(world.step());
    let wiki = world.log().last().unwrap().clone();
    assert_eq!((world.leaving(), world.standing("srv_1")), (None, Standing::Active), "{wiki}");
    assert!(
        wiki.starts_with("autoscaler: stopped draining srv_1 (wiki's production has a custom domain"),
        "{wiki}"
    );
}

/// `Cancel` in `specs/tla/Moves.tla`: a server that drains goes on draining, and the drain may book the app again. Each way
/// a move is cancelled, here of one for memory that was under way as a person's drain began.
fn a_cancelled_one_leaves_the_drain(cancel: impl Fn(&World, &MoveId), why: &str) {
    let world = running(&["docs", "shop"]);
    let docs = world.leaves_for_memory("docs");
    world.drain("srv_1").unwrap();
    cancel(&world, &docs);
    assert_eq!(world.phase(&docs), MovePhase::Cancelled);
    assert_eq!(world.standing("srv_1"), Standing::Draining, "it takes no new apps");
    let said = format!("memory: stopped moving docs's production to srv_2: it stays on srv_1 ({why})");
    assert!(world.log().contains(&said), "{:?}", world.log());
    call_in(&world);
    world.step();
    assert_eq!(world.leaving(), Some(("docs".to_owned(), MoveCause::Drain)), "the drain books it");
}

#[test]
fn a_drain_goes_on_when_the_target_could_not_stage_the_build_of_a_move_for_memory() {
    a_cancelled_one_leaves_the_drain(
        |world, docs| assert!(world.report("srv_2", docs, MoveStep::Failed("npm ci failed".to_owned()))),
        "srv_2 could not stage its build: npm ci failed",
    );
}

#[test]
fn a_drain_goes_on_when_the_target_of_a_move_for_memory_stopped_calling_in() {
    a_cancelled_one_leaves_the_drain(
        |world, _| {
            world.clock.advance(Duration::from_secs(5 * 60));
            // The same turn goes on with the drain, which would stop with nowhere to go: srv_3 has room.
            let report = AgentReport::new("0.1.0", Some(4096));
            block_on(world.servers.seen(&server("srv_3"), &world.team, &report, world.clock.now())).unwrap();
            assert!(world.step());
        },
        "srv_2 stopped calling in",
    );
}

#[test]
fn a_drain_goes_on_when_a_move_for_memory_did_not_switch_in_45_minutes() {
    a_cancelled_one_leaves_the_drain(
        |world, _| {
            world.clock.advance(Duration::from_secs(45 * 60));
            call_in(world);
            assert!(world.step());
        },
        "it did not switch within 45 minutes of its booking",
    );
}

#[test]
fn a_cancelled_move_of_a_drain_still_stops_it_after_an_app_has_left_for_memory() {
    let world = running(&["docs", "shop"]);
    let docs = world.leaves_for_memory("docs");
    world.switches(&docs);
    let shop = world.drain("srv_1").unwrap().moving.unwrap().id;
    assert!(world.report("srv_2", &shop, MoveStep::Failed("npm ci failed".to_owned())));
    assert_eq!(world.standing("srv_1"), Standing::Active);
    assert!(world.log().last().unwrap().ends_with("npm ci failed; srv_1 takes apps again)"));
}

#[test]
fn the_autoscaler_begins_no_drain_until_the_app_that_leaves_for_memory_runs_on_its_target() {
    let world = running(&["docs", "shop"]);
    let docs = world.leaves_for_memory("docs");
    let changes_nothing = |after: &str| {
        assert_eq!(world.autoscaler_drains(), None, "{after}");
        assert_eq!((world.standing("srv_1"), world.log()), (Standing::Active, vec![]), "{after}");
    };
    changes_nothing("booked");
    for (from, step) in SWITCHES {
        changes_nothing(&format!("before {step:?}"));
        assert!(world.report(from, &docs, step));
    }
    assert_eq!(world.autoscaler_drains().map(|m| m.project.to_string()), Some("shop".to_owned()));
    assert_eq!(world.standing("srv_1"), Standing::Draining);
}

/// Another control plane books the move between the autoscaler's look and its own booking: left draining, the server
/// would go on as a person's drain, pinned productions and all.
#[test]
fn the_autoscaler_takes_back_a_drain_when_an_app_began_to_leave_for_memory_meanwhile() {
    let world = running(&["docs", "shop"]);
    let moving = for_memory("shop", world.clock.now());
    world.servers.before_the_next_booking(move |servers| assert!(block_on(servers.book(moving)).unwrap()));
    assert_eq!(world.autoscaler_drains(), None);
    assert_eq!(world.leaving(), Some(("shop".to_owned(), MoveCause::Memory)));
    assert_eq!((world.standing("srv_1"), world.log()), (Standing::Active, vec![]));
}
