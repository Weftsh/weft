//! A rebuild for a server an app is moving to (decision 0071): the move holds room there, so the server may build
//! the app before the switch places it there.

use weft_domain::{AgentReport, EnvTarget, Move, MoveCause, MoveEvent, MoveId, MovePhase, TeamId, Timestamp};
use weft_ports::{MoveStore, ServerStore};
use weft_testkit::block_on;

use super::{World, live_on_s1, project, server};

fn called_in(world: &World, id: &str) {
    let report = AgentReport::new("0.1.0", Some(4096));
    block_on(world.servers.seen(&server(id), &TeamId::first(), &report, Timestamp::from_millis(0))).unwrap();
}

fn booking(environment: EnvTarget) -> Move {
    Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: TeamId::first(),
        project: project().id,
        environment,
        from: server("s1"),
        to: server("s2"),
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: Timestamp::from_millis(0),
        changed_at: Timestamp::from_millis(0),
        names_at: None,
        why: None,
    }
}

#[test]
fn builds_an_app_again_for_the_server_it_moves_to_while_the_move_holds_room_there() {
    let world = World::new();
    called_in(&world, "s1");
    called_in(&world, "s2");
    let revision = live_on_s1(&world, &"c".repeat(40));
    let rebuild =
        |on: &str| block_on(world.builds().rebuild(&project(), &revision, &server(on), "f1")).unwrap();
    assert_eq!(rebuild("s2"), None, "nothing moves shop to s2 yet");
    assert!(
        !block_on(world.servers.book(booking(EnvTarget::Preview))).unwrap(),
        "shop's previews are not placed"
    );
    assert!(block_on(world.servers.book(booking(EnvTarget::Production))).unwrap());
    let job = rebuild("s2").expect("booked: s2 may build shop's production");
    assert_eq!(job.kind.only_for(), Some(&server("s2")), "for s2 alone");
    assert_eq!(rebuild("s3"), None, "the move holds room on s2, not s3");
    let id = MoveId::parse("mov_1").unwrap();
    let now = Timestamp::from_millis(1);
    assert!(block_on(world.servers.advance(&id, MoveEvent::Cancel, now, Some("stopped"))).unwrap());
    let cancelled = block_on(world.builds().rebuild(&project(), &revision, &server("s2"), "f2")).unwrap();
    assert_eq!(cancelled, None, "a cancelled move holds no room: shop stays on s1 alone");
}
