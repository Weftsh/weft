//! When a move is led: right after its switch, or at the loop's next turn if whoever switched it did not.

use super::*;

fn led_at(world: &World, id: &MoveId) -> Option<Timestamp> {
    block_on(world.servers.find_move(id)).unwrap().unwrap().led_at
}

/// `docs`'s move, taken to `phase` in the store alone, as a control plane does that stops right after its switch, or one
/// of a release that leads no move.
fn switched_and_not_led(world: &World, phase: MovePhase) -> MoveId {
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    for event in [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start] {
        if world.phase(&docs) != phase {
            assert!(block_on(world.servers.advance(&docs, event, world.clock.now(), None)).unwrap());
        }
    }
    assert_eq!((world.phase(&docs), led_at(world, &docs)), (phase, None));
    docs
}

#[test]
fn a_move_is_led_right_after_the_old_servers_word_switched_it() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    world.step();
    world.report("srv_2", &docs, MoveStep::Staged);
    world.step();
    assert_eq!(led_at(&world, &docs), None, "it has not switched");
    world.clock.advance(Duration::from_secs(60));
    assert!(world.report("srv_1", &docs, MoveStep::Stopped));
    let switched = world.clock.now();
    assert_eq!(led_at(&world, &docs), Some(switched));
    world.clock.advance(Duration::from_secs(60));
    world.report("srv_1", &docs, MoveStep::Stopped);
    world.report("srv_2", &docs, MoveStep::Running);
    world.step();
    assert_eq!(led_at(&world, &docs), Some(switched), "once");
}

/// The switch is kept by then: a report that failed would keep it from the server that is to start the app.
#[test]
fn a_switch_is_told_also_when_the_move_could_not_be_led_and_the_loop_leads_it() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    world.report("srv_2", &docs, MoveStep::Staged);
    world.servers.fail_leads(true);
    let told = block_on(world.moving().report(&server("srv_1"), &docs, MoveStep::Stopped));
    assert_eq!(told.map_err(|e| e.to_string()), Ok(true), "it switched, and is announced");
    assert_eq!((world.phase(&docs), led_at(&world, &docs)), (MovePhase::Switched, None));
    let turn = block_on(world.moving().step(true, &world.builds()));
    assert!(matches!(turn, Err(MoveError::Unavailable(_))), "the loop says that it cannot be led: {turn:?}");
    world.servers.fail_leads(false);
    world.clock.advance(Duration::from_secs(30));
    world.step();
    assert_eq!(led_at(&world, &docs), Some(world.clock.now()));
}

#[test]
fn a_move_found_switched_or_started_and_not_led_is_led_at_the_loops_next_turn() {
    for phase in [MovePhase::Switched, MovePhase::Started] {
        let world = pool();
        let docs = switched_and_not_led(&world, phase);
        world.clock.advance(Duration::from_secs(20));
        world.step();
        assert_eq!(led_at(&world, &docs), Some(world.clock.now()), "{phase:?}");
    }
}

/// The names moved long ago, and yet the old server forwards for ten minutes more once visitors are led.
#[test]
fn a_move_led_late_ends_ten_minutes_after_it_was_led() {
    let world = pool();
    let docs = switched_and_not_led(&world, MovePhase::Started);
    assert!(block_on(world.servers.names_moved(&docs, world.clock.now())).unwrap());
    world.clock.advance(Duration::from_secs(30 * 60));
    world.step();
    world.clock.advance(Duration::from_secs(10 * 60 - 1));
    world.step();
    assert_eq!(world.phase(&docs), MovePhase::Started);
    world.clock.advance(Duration::from_secs(1));
    world.step();
    assert_eq!(world.phase(&docs), MovePhase::Done);
}
