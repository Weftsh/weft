//! A failed server's app whose move had switched onto it (decision 0177, `specs/tla/Moves.tla`'s `MovesFailMC`): it
//! starts elsewhere like any other, and its move ends with the failover, told once, before the app's own entry.

use weft_domain::MoveId;

use super::*;

/// Why srv_b counts as failed 31 s after its agent last called, its router refusing nothing but timing out.
const WHY: &str = "its agent has not called for 31 s and its router was not reached: connection timed out";

/// srv_a, running shop's production, drained onto srv_b, the one other server then, its move taken as far as
/// `events`; then srv_c calls in, with room for shop.
fn moved_onto_srv_b(events: &[MoveEvent]) -> (World, MoveId) {
    let world = World::new();
    world.calls("srv_a", Some("203.0.113.1"));
    world.calls("srv_b", Some("198.51.100.2"));
    world.runs("shop", EnvTarget::Production, "srv_a");
    let ids = SequentialIds::default();
    let moving = Moving {
        team: &world.team,
        servers: &world.servers,
        projects: &world.projects,
        activity: &world.activity,
        domains: &world.domains,
        published: false,
        ids: &ids,
        clock: &world.clock,
    };
    let id = block_on(moving.drain("srv_a", "octocat")).unwrap().moving.unwrap().id;
    for event in events {
        assert!(block_on(world.servers.advance(&id, *event, world.clock.now(), None)).unwrap(), "{event:?}");
    }
    world.calls("srv_c", Some("192.0.2.3"));
    (world, id)
}

impl World {
    fn phase(&self, id: &MoveId) -> MovePhase {
        block_on(self.servers.find_move(id)).unwrap().unwrap().phase
    }
}

#[test]
fn starts_an_app_whose_move_switched_onto_a_failed_server_elsewhere_and_stops_the_move() {
    let switched = [MoveEvent::Stage, MoveEvent::Switch];
    let started = [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start];
    for events in [&switched[..], &started[..]] {
        let (world, id) = moved_onto_srv_b(events);
        assert_eq!(world.placed(), ["shop production on srv_b"], "the switch placed shop on srv_b");
        world.later(31, &[("srv_a", Some("203.0.113.1")), ("srv_c", Some("192.0.2.3"))]);
        let passed = world.pass();
        assert_eq!((passed[0].server.as_str(), passed[0].moved.len()), ("srv_b", 1), "{events:?}");
        assert_eq!(world.placed(), ["shop production on srv_c"], "srv_a is draining, so srv_c takes it");
        assert_eq!(world.phase(&id), MovePhase::Cancelled, "{events:?}");
        let told = world.told();
        let last_three = told.get(told.len() - 3..).unwrap();
        assert_eq!(
            last_three,
            [
                format!("weft: stopped moving shop's production from srv_a to srv_b (srv_b failed: {WHY})"),
                format!("weft: started shop's production again on srv_c: srv_b stopped answering ({WHY})"),
                offline_entry("srv_b", 31, "connection timed out"),
            ],
            "{told:?}"
        );
        assert!(world.pass().is_empty(), "srv_b holds nothing more");
        assert_eq!(world.told(), told, "each said once");
    }
}

#[test]
fn says_nothing_of_a_move_another_control_planes_failover_ended() {
    let (world, id) = moved_onto_srv_b(&[MoveEvent::Stage, MoveEvent::Switch]);
    world.later(31, &[("srv_a", Some("203.0.113.1")), ("srv_c", Some("192.0.2.3"))]);
    let shop = block_on(world.servers.placements()).unwrap().remove(0);
    let now = world.clock.now();
    let to = server("srv_c");
    let other = world.servers.fail_over(&shop, &to, failover::cutoff(now), now, "srv_b failed");
    assert!(block_on(other).unwrap(), "another control plane failed shop over first");
    let before = world.told();
    assert!(world.pass().is_empty(), "srv_b holds nothing for this one to do");
    assert_eq!(world.told(), before);
    assert_eq!(world.phase(&id), MovePhase::Cancelled);
}

#[test]
fn leaves_a_move_that_switched_off_a_failed_server_to_run_its_course() {
    let (world, id) = moved_onto_srv_b(&[MoveEvent::Stage, MoveEvent::Switch]);
    world.later(31, &[("srv_b", Some("198.51.100.2")), ("srv_c", Some("192.0.2.3"))]);
    assert!(world.pass().is_empty(), "srv_a runs nothing and holds no room: shop runs on srv_b");
    assert_eq!(world.phase(&id), MovePhase::Switched);
    assert_eq!(world.placed(), ["shop production on srv_b"]);
}

#[test]
fn a_move_onto_a_failed_server_is_cancelled_with_its_entry_or_waits_for_the_next_pass() {
    let onto_failed = || {
        let (world, id) = moved_onto_srv_b(&[]);
        world.later(31, &[("srv_a", Some("203.0.113.1")), ("srv_c", Some("192.0.2.3"))]);
        (world, id)
    };
    let (untold, id) = onto_failed();
    let before = untold.told();
    untold.activity.refuse_for(&untold.team);
    assert!(untold.pass()[0].unfinished.is_some());
    assert_eq!((untold.phase(&id), untold.told()), (MovePhase::Booked, before.clone()), "as it was");

    let (world, id) = onto_failed();
    assert_eq!(world.pass()[0].unfinished, None);
    assert_eq!(world.phase(&id), MovePhase::Cancelled);
    let stopped = format!("weft: stopped moving shop's production from srv_a to srv_b (srv_b failed: {WHY})");
    assert_eq!(world.told().split_off(before.len()), [stopped]);
}
