//! A rebuild for a server an app is moving to (decision 0071): the move holds room there, so the server may build
//! the app before the switch places it there.

use weft_domain::{
    AgentReport, BuildEnd, EnvTarget, JobId, JobKind, JobState, Move, MoveCause, MoveEvent, MoveId,
    MovePhase, Placement, Project, ProjectId, ProjectSlug, REBUILD_ROUND, RevisionId, RevisionStatus,
    Standing, TeamId, Timestamp,
};
use weft_ports::{JobQueue, MoveStore, ServerStore};
use weft_testkit::block_on;

use super::{BuildError, World, live_on_s1, project, server, shop};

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
        led_at: None,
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
        block_on(world.builds().rebuild(&[project()], &project(), &revision, &server(on), "f1", false))
            .unwrap()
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
        block_on(world.builds().rebuild(&[project()], &project(), &revision, &server("s2"), "f2", false))
            .unwrap();
    assert_eq!(cancelled, None, "a cancelled move holds no room: shop stays on s1 alone");
}

/// One deployed from a folder has no commit (decision 0096): its build is only ever taken from the team's bucket, and
/// one that no copy was there for is asked for again in the next round (`RebuildFolderMC` in `specs/tla`).
#[test]
fn asks_for_a_folders_build_only_where_it_can_be_taken_and_again_in_a_later_round() {
    let world = World::new();
    called_in(&world, "s1");
    called_in(&world, "s2");
    let (revision, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let claim = |on: &str| block_on(world.builds().claim(&server(on), &TeamId::first(), &shop())).unwrap();
    let report = |id: &JobId, on: &str, end| {
        block_on(world.builds().report(id, &server(on), end, Vec::new(), None, None)).unwrap()
    };
    report(&claim("s1").unwrap().id, "s1", BuildEnd::Ready);
    assert!(block_on(world.servers.book(booking(EnvTarget::Production))).unwrap());
    let rebuild = |takes_kept| {
        let (ours, on) = ([project()], server("s2"));
        block_on(world.builds().rebuild(&ours, &project(), &revision.id, &on, "f1", takes_kept)).unwrap()
    };
    assert_eq!(rebuild(false), None, "no bucket, or an agent that would clone the branch");
    let job = rebuild(true).expect("s2 may take it from the team's bucket");
    let JobKind::Build { commit, again, .. } = &job.kind else { panic!("a build") };
    assert_eq!((commit, again.is_some()), (&None, true), "nothing to build it from");
    assert_eq!(rebuild(true).map(|same| same.id), Some(job.id.clone()), "one at a time");
    assert_eq!(claim("s2").map(|taken| taken.id), Some(job.id.clone()));
    report(&job.id, "s2", BuildEnd::Failed("the bucket does not hold it".to_owned()));
    assert_eq!(world.status(&revision.id), RevisionStatus::Ready, "the deployment is as it was");
    assert_eq!(rebuild(true).map(|gave_up| gave_up.id), Some(job.id.clone()), "not again in this round");
    world.clock.advance(REBUILD_ROUND);
    assert!(rebuild(true).is_some_and(|next| next.id != job.id), "its copy may have come since");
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

/// `Hand` in `specs/tla/AppMemory.tla`: shop's deploy waits for the switch, and holds up nobody else's.
#[test]
fn a_deploy_of_an_app_that_moves_for_memory_waits_and_its_server_builds_another_in_the_same_ask() {
    let world = World::new();
    called_in(&world, "s1");
    let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(4096)) };
    block_on(world.servers.seen(&server("s2"), &TeamId::first(), &report, Timestamp::from_millis(0)))
        .unwrap();
    live_on_s1(&world, &"c".repeat(40));
    let drain = booking(EnvTarget::Production);
    let id = drain.id.clone();
    let for_memory = Move { memory_mb: 2048, cause: MoveCause::Memory, ..drain };
    assert!(block_on(world.servers.book(for_memory)).unwrap());
    let (_, shops) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let (_, blogs) = block_on(world.builds().deploy(&blog(), "main", None)).unwrap();
    let ours = [project(), blog()];
    let claims = |on: &str| {
        let given = block_on(world.builds().claim(&server(on), &TeamId::first(), &ours)).unwrap();
        given.map(|job| job.id)
    };
    assert_eq!(claims("s1"), Some(blogs.id), "shop's is older, and waits");
    let reached = |event| {
        assert!(block_on(world.servers.advance(&id, event, Timestamp::from_millis(1), None)).unwrap());
    };
    assert_eq!((claims("s1"), claims("s2")), (None, None), "booked");
    reached(MoveEvent::Stage);
    assert_eq!((claims("s1"), claims("s2")), (None, None), "staged");
    reached(MoveEvent::Switch);
    assert_eq!((claims("s1"), claims("s2")), (None, Some(shops.id)), "shop runs on s2 now");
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
        block_on(world.builds().rebuild(&[project()], &project(), revision, &server(on), folder, false))
            .unwrap()
    };
    assert_eq!(rebuild(&revision, "s2", "f1"), None, "shop is placed on s1, not s2");
    assert_eq!(rebuild(&revision, "s1", "../../etc"), None, "a folder name that is not plain");
    let (building, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    assert_eq!(rebuild(&building.id, "s1", "f1"), None, "still building: its build is under way");
    assert_eq!(rebuild(&RevisionId::parse("rev_unknown").unwrap(), "s1", "f1"), None);
}

fn blog() -> Project {
    Project { id: ProjectId::parse("prj_2").unwrap(), name: ProjectSlug::parse("blog").unwrap(), ..project() }
}

/// shop, with nothing routed, moves from s1 to s2, and blog lives `on` one of the two. A deploy of each waits, shop's the
/// older: the jobs of both.
fn one_moves_beside_blog(world: &World, on: &str) -> [JobId; 2] {
    failed_on_s1(world);
    let app = Placement {
        project: blog().id,
        environment: EnvTarget::Production,
        server: server(on),
        memory_mb: 512,
        placed_at: Timestamp::from_millis(0),
    };
    block_on(world.servers.place(app)).unwrap();
    drains_s1_onto_s2(world);
    [project(), blog()].map(|app| block_on(world.builds().deploy(&app, "main", None)).unwrap().1.id)
}

fn claims(world: &World, on: &str) -> Result<Option<JobId>, BuildError> {
    let claimed = block_on(world.builds().claim(&server(on), &TeamId::first(), &[project(), blog()]));
    claimed.map(|job| job.map(|job| job.id))
}

/// Which of its two servers builds it hangs on whether production serves something: neither does until that is known.
#[test]
fn a_moving_app_whose_production_does_not_read_back_waits_and_both_its_servers_build_the_others() {
    for on in ["s1", "s2"] {
        let world = World::new();
        let [shops, blogs] = one_moves_beside_blog(&world, on);
        world.deployments.unread_alias(&project().id, true);
        assert_eq!(claims(&world, on), Ok(Some(blogs.clone())), "blog lives on {on}");
        let builds = world.builds();
        let built = block_on(builds.report(&blogs, &server(on), BuildEnd::Ready, Vec::new(), None, None));
        assert_eq!(built.unwrap().status, RevisionStatus::Ready, "blog lives on {on}");
        assert_eq!((claims(&world, "s1"), claims(&world, "s2")), (Ok(None), Ok(None)), "blog on {on}");
        let waits = block_on(world.jobs.get(&shops)).unwrap().unwrap().lease;
        assert_eq!((waits.state, waits.attempts), (JobState::Queued, 0), "blog on {on}");
        world.deployments.unread_alias(&project().id, false);
        assert_eq!((claims(&world, "s1"), claims(&world, "s2")), (Ok(None), Ok(Some(shops))), "blog on {on}");
    }
}

#[test]
fn a_store_that_does_not_answer_for_a_moving_app_fails_the_claim() {
    let world = World::new();
    let [shops, blogs] = one_moves_beside_blog(&world, "s1");
    world.deployments.fail_reads(true);
    for on in ["s1", "s2"] {
        let failed = claims(&world, on).unwrap_err().to_string();
        assert!(failed.contains("the connection was lost"), "{on}: {failed}");
    }
    world.deployments.fail_reads(false);
    assert_eq!((claims(&world, "s1"), claims(&world, "s2")), (Ok(Some(blogs)), Ok(Some(shops))));
}
