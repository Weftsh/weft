//! Where a drain stops: an app that fits nowhere, and, on the autoscaler's drain alone, a production a custom domain
//! pins to its server; and a move whose target cannot stage its build.

use std::time::Duration;

use weft_domain::CustomDomain;
use weft_ports::DomainStore;

use super::*;

/// Once srv_1's last app fits nowhere, the drain stops and says why; the apps already moved stay moved.
#[test]
fn a_drain_stops_where_the_next_app_fits_nowhere() {
    let world = World::new();
    world.connected("srv_1", 2048);
    world.connected("srv_2", 512);
    world.runs("docs", "srv_1");
    world.runs("shop", "srv_1");
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    for (from, step) in
        [("srv_2", MoveStep::Staged), ("srv_1", MoveStep::Stopped), ("srv_2", MoveStep::Running)]
    {
        world.report(from, &docs, step);
    }
    world.step();
    assert_eq!(world.where_is("docs"), "srv_2");
    assert_eq!(world.where_is("shop"), "srv_1");
    assert_eq!(world.standing("srv_1"), Standing::Active, "it takes apps again");
    let said = world.log().last().unwrap().clone();
    assert!(
        said.starts_with("drain: stopped draining srv_1 (shop's production fits on no other server"),
        "{said}"
    );
    assert!(said.ends_with("srv_1 keeps it, and takes apps again)"), "{said}");
}

/// `StepToldMC.must-fail-split.cfg`: a drain goes on standing until the log can say that it stopped, and why.
#[test]
fn a_drain_stops_only_once_the_log_can_say_so() {
    let world = World::new();
    world.connected("srv_1", 2048);
    world.connected("srv_2", 512);
    world.runs("shop", "srv_1");
    world.runs("blog", "srv_2");
    let (active, draining) = (Standing::Active, Standing::Draining);
    assert!(block_on(world.servers.stand(&server("srv_1"), active, draining, false)).unwrap());
    world.activity.refuse_for(&world.team);
    let turn = || block_on(world.moving().step(true, &world.builds()));
    assert!(matches!(turn(), Err(MoveError::Unavailable(_))));
    assert_eq!((world.standing("srv_1"), world.log()), (draining, vec![]));
    world.activity.refuse_for(&TeamId::parse("team_other").unwrap());
    assert!(turn().unwrap(), "the next turn stops it");
    assert!(!turn().unwrap());
    let log = world.log();
    assert_eq!((world.standing("srv_1"), log.len()), (active, 1), "{log:?}");
    assert!(log[0].starts_with("drain: stopped draining srv_1 (shop's production fits on no"), "{log:?}");
}

#[test]
fn the_autoscalers_drain_stops_at_a_production_a_custom_domain_pins_and_a_persons_does_not() {
    let world = pool();
    let apex = CustomDomain::parse("shop.example", &[]).unwrap();
    block_on(world.domains.add(&ProjectId::parse("shop").unwrap(), &apex)).unwrap();
    let first =
        block_on(world.moving().drain_for("srv_1", MoveCause::Autoscaler, "autoscaler", "", &world.builds()))
            .unwrap();
    let booked = first.moving.expect("docs moves first");
    assert_eq!(booked.project.as_str(), "docs");
    for (from, step) in
        [("srv_2", MoveStep::Staged), ("srv_1", MoveStep::Stopped), ("srv_2", MoveStep::Running)]
    {
        assert!(world.report(from, &booked.id, step));
    }
    assert!(world.lead(LedBy::Anything));
    assert!(block_on(world.servers.names_moved(&booked.id, world.clock.now())).unwrap());
    // No step ran in docs's forwarding window (the control plane was down, say): the step that ends it books next.
    world.clock.advance(Duration::from_secs(11 * 60));
    for (id, memory_mb) in [("srv_1", 2048), ("srv_2", 4096), ("srv_3", 2048)] {
        world.connected(id, memory_mb);
    }
    assert!(world.step(), "docs's move ends, and shop's would be next");
    assert_eq!(world.standing("srv_1"), Standing::Active, "the drain stopped at shop");
    assert_eq!(world.where_is("shop"), "srv_1");
    let log = world.log();
    let stopped = log.last().unwrap();
    assert!(
        stopped.starts_with("autoscaler: stopped draining srv_1 (shop's production has a custom domain"),
        "{log:?}"
    );
    let by_hand = world.drain("srv_1").unwrap();
    assert_eq!(
        by_hand.moving.map(|m| m.project.to_string()),
        Some("shop".to_owned()),
        "a person's drain moves it"
    );
}

/// A rebuild for the target that fails is its stage failing; one for any other server or app moves nothing.
#[test]
fn a_rebuild_that_fails_on_the_target_cancels_the_move_it_was_for() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    let failed = |on: &str, project: &str, environment| {
        let project = ProjectId::parse(project).unwrap();
        block_on(world.moving().stage_failed(&server(on), &project, &[environment], "npm ci failed")).unwrap()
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

/// Of a turn whose entry cannot be written, `StepToldMC.must-fail-split.cfg`: move `id` and srv_1 stand as before, with
/// nothing more in the log. The next turn makes the change and writes one entry, which is the answer; a third, none.
pub(super) fn told_by_the_next_turn(
    world: &World,
    id: &MoveId,
    turn: impl Fn() -> Result<bool, MoveError>,
) -> String {
    let stands = || (block_on(world.servers.find_move(id)).unwrap().unwrap(), world.standing("srv_1"));
    let (as_it_was, before) = (stands(), world.log());
    world.activity.fail_next_word();
    assert!(matches!(turn(), Err(MoveError::Unavailable(_))), "it cannot be told of, so it is not done");
    assert_eq!((stands(), world.log()), (as_it_was, before.clone()));
    assert!(turn().unwrap(), "the next turn makes the change");
    let mut log = world.log();
    assert_eq!(log.len(), before.len() + 1, "{log:?}");
    assert!(!turn().unwrap());
    assert_eq!(world.log(), log, "told once");
    log.pop().unwrap()
}

#[test]
fn a_move_is_called_off_only_once_the_log_can_say_so() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    world.clock.advance(Duration::from_secs(45 * 60));
    world.connected("srv_2", 4096);
    let told = told_by_the_next_turn(&world, &docs, || block_on(world.moving().step(true, &world.builds())));
    assert_eq!((world.phase(&docs), world.standing("srv_1")), (MovePhase::Cancelled, Standing::Active));
    assert_eq!(
        told,
        "drain: stopped moving docs's production to srv_2: it stays on srv_1 (it did not switch within 45 minutes of \
         its booking; srv_1 takes apps again)"
    );
}

/// `WhoDrainsMC.must-fail-cancels-any.cfg`: the drain that goes on is a person's, and the entry does not say it stopped.
#[test]
fn a_move_of_the_autoscalers_called_off_on_a_persons_drain_does_not_say_that_it_stopped() {
    let world = pool();
    let begun = world.moving();
    let begun = block_on(begun.drain_for("srv_1", MoveCause::Autoscaler, "autoscaler", "", &world.builds()));
    let docs = begun.unwrap().moving.unwrap().id;
    let draining = Standing::Draining;
    assert!(block_on(world.servers.stand(&server("srv_1"), draining, draining, false)).unwrap());
    assert!(world.report("srv_2", &docs, MoveStep::Failed("npm ci failed".to_owned())));
    assert_eq!((world.phase(&docs), world.standing("srv_1")), (MovePhase::Cancelled, draining));
    assert_eq!(
        world.log().last().unwrap(),
        "autoscaler: stopped moving docs's production to srv_2: it stays on srv_1 (srv_2 could not stage its build: \
         npm ci failed)"
    );
}

#[test]
fn a_move_ends_only_once_the_log_can_say_so() {
    let world = World::new();
    world.connected("srv_1", 2048);
    world.connected("srv_2", 4096);
    world.runs("docs", "srv_1");
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    for (from, step) in
        [("srv_2", MoveStep::Staged), ("srv_1", MoveStep::Stopped), ("srv_2", MoveStep::Running)]
    {
        assert!(world.report(from, &docs, step));
    }
    assert!(world.lead(LedBy::Anything));
    assert!(block_on(world.servers.names_moved(&docs, world.clock.now())).unwrap());
    world.clock.advance(Duration::from_secs(10 * 60));
    let told = told_by_the_next_turn(&world, &docs, || block_on(world.moving().step(true, &world.builds())));
    assert_eq!(world.phase(&docs), MovePhase::Done);
    assert_eq!(
        told,
        "drain: moved docs's production from srv_1 to srv_2 (it runs there, and the names point there)"
    );
}
