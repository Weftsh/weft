//! A rebuild for a server an app is moving to (decision 0071): the move holds room there, so the server may build
//! the app before the switch places it there.

use weft_domain::{
    AgentReport, BuildEnd, EnvTarget, JobId, Move, MoveCause, MoveEvent, MoveId, MovePhase, RevisionId,
    RevisionStatus, Standing, TeamId, Timestamp,
};
use weft_ports::{MoveStore, ServerStore};
use weft_testkit::block_on;

use super::{World, live_on_s1, project, server, shop};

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
    let rebuild = |on: &str| {
        block_on(world.builds().rebuild(&[project()], &project(), &revision, &server(on), "f1")).unwrap()
    };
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
    let cancelled =
        block_on(world.builds().rebuild(&[project()], &project(), &revision, &server("s2"), "f2")).unwrap();
    assert_eq!(cancelled, None, "a cancelled move holds no room: shop stays on s1 alone");
}

/// Places shop's production on s1 by s1 claiming its first deploy, which then fails there, as a Node build does on a
/// server without libatomic1: shop is placed on s1 and nothing of it is routed.
fn failed_on_s1(world: &World) {
    called_in(world, "s1");
    called_in(world, "s2");
    block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let job = block_on(world.builds().claim(&server("s1"), &TeamId::first(), &shop())).unwrap().unwrap();
    let failed = BuildEnd::Failed("node: error while loading shared libraries: libatomic.so.1".to_owned());
    block_on(world.builds().report(&job.id, &server("s1"), failed, Vec::new(), None, None)).unwrap();
}

fn drains_s1_onto_s2(world: &World) {
    block_on(world.servers.stand(&server("s1"), Standing::Active, Standing::Draining, false)).unwrap();
    assert!(block_on(world.servers.book(booking(EnvTarget::Production))).unwrap());
}

fn claimed_by(world: &World, id: &str) -> Option<JobId> {
    block_on(world.builds().claim(&server(id), &TeamId::first(), &shop())).unwrap().map(|job| job.id)
}

#[test]
fn builds_a_deploy_of_an_app_with_nothing_routed_on_the_server_it_moves_to() {
    let world = World::new();
    failed_on_s1(&world);
    drains_s1_onto_s2(&world);
    let (again, job) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    assert_eq!(
        claimed_by(&world, "s1"),
        None,
        "s1 is draining and shop is moving off it: s1 does not build it"
    );
    assert_eq!(claimed_by(&world, "s3"), None, "shop moves to s2, not s3");
    assert_eq!(claimed_by(&world, "s2"), Some(job.id.clone()), "s2, where shop moves, builds the deploy");
    let ready = block_on(world.builds().report(
        &job.id,
        &server("s2"),
        BuildEnd::Ready,
        Vec::new(),
        Some("c".repeat(40)),
        None,
    ))
    .unwrap();
    assert_eq!(ready.id, again.id);
    assert_eq!(ready.status, RevisionStatus::Ready, "built on s2, shop's deploy goes live");
}

#[test]
fn keeps_building_a_deploy_where_a_routed_app_is_placed_while_it_moves() {
    let world = World::new();
    called_in(&world, "s1");
    called_in(&world, "s2");
    live_on_s1(&world, &"c".repeat(40));
    drains_s1_onto_s2(&world);
    let (_, job) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    assert_eq!(
        claimed_by(&world, "s2"),
        None,
        "shop is live on s1: s2 stages that build, it takes no deploy"
    );
    assert_eq!(
        claimed_by(&world, "s1"),
        Some(job.id),
        "shop's deploys are built where it is placed until it moves"
    );
}

#[test]
fn builds_a_deploy_where_it_is_placed_while_no_move_of_it_is_booked() {
    let world = World::new();
    failed_on_s1(&world);
    let (_, job) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    assert_eq!(claimed_by(&world, "s2"), None, "nothing moves shop to s2");
    assert_eq!(claimed_by(&world, "s1"), Some(job.id));
}

#[test]
fn rebuilds_only_a_ready_revision_of_an_app_placed_on_the_server_that_asks() {
    let world = World::new();
    let revision = live_on_s1(&world, &"c".repeat(40));
    let rebuild = |revision: &RevisionId, on: &str, folder: &str| {
        block_on(world.builds().rebuild(&[project()], &project(), revision, &server(on), folder)).unwrap()
    };
    assert_eq!(rebuild(&revision, "s2", "f1"), None, "shop is placed on s1, not s2");
    assert_eq!(rebuild(&revision, "s1", "../../etc"), None, "a folder name that is not plain");
    let (building, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    assert_eq!(rebuild(&building.id, "s1", "f1"), None, "still building: its build is under way");
    assert_eq!(rebuild(&RevisionId::parse("rev_unknown").unwrap(), "s1", "f1"), None);
}
