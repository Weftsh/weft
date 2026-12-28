//! A server is handed a deploy with the memory its project says now, or passes over it while it has no room for that
//! (decision 0257): `Hand` in `specs/tla/AppMemory.tla`. What figure that is, and whether it fits, is
//! `weft_domain::hand`'s to say, tested there and with the stores: here it is that a claim asks it for the deploy it is
//! about to take, for no other, and goes on to other work where it is refused.

use weft_domain::{
    JobId, JobKind, JobState, Lease, Move, MoveCause, MoveId, MovePhase, ProjectId, ProjectSlug, RunCommand,
    Say, Wants,
};
use weft_ports::{Clock, FigureStore, JobQueue, MoveStore};

use super::super::super::PUSHED;
use super::*;

fn blog() -> Project {
    let (id, name) = (ProjectId::parse("prj_2").unwrap(), ProjectSlug::parse("blog").unwrap());
    Project { id, name, ..project() }
}

/// `of` is deployed, a second after whatever was before: its deployment and the job of it.
fn deployed(world: &World, of: &Project, branch: &str) -> (RevisionId, JobId) {
    world.wait(1);
    let (made, job) = block_on(world.builds().deploy(of, branch, Some(PUSHED.to_owned()))).unwrap();
    (made.id, job.id)
}

/// What s1 is given as it asks, shop's projects saying `production` and 256 MB.
fn given(world: &World, production: &str) -> Option<JobId> {
    asks(world, "s1", production)
}

fn asks(world: &World, on: &str, production: &str) -> Option<JobId> {
    let ours = [shop(production, "default"), blog()];
    block_on(world.builds().claim(&server(on), &TeamId::first(), &ours)).unwrap().map(|job| job.id)
}

fn ends(world: &World, job: &JobId, end: BuildEnd) {
    block_on(world.builds().report(job, &server("s1"), end, Vec::new(), None, None)).unwrap();
}

/// s1 with `memory_mb` and an agent that takes figures. `of` is live on it, each with the 512 MB of one that sets nothing.
fn live(memory_mb: u64, of: &[Project]) -> (World, Vec<RevisionId>) {
    live_in(World::new(), memory_mb, of)
}

fn live_in(world: World, memory_mb: u64, of: &[Project]) -> (World, Vec<RevisionId>) {
    calls_in(&world, "s1", memory_mb, true);
    let live = of.iter().map(|project| {
        let (revision, job) = deployed(&world, project, "main");
        assert_eq!(given(&world, "default"), Some(job.clone()));
        ends(&world, &job, BuildEnd::Ready);
        revision
    });
    let live = live.collect();
    assert_eq!(says(&world), None, "an app with nothing set has nothing written");
    (world, live)
}

fn production(world: &World) -> Option<(String, u64)> {
    set_aside(world, EnvTarget::Production)
}

/// Who has the say over the memory of shop's production.
fn says(world: &World) -> Option<Say> {
    let says = block_on(world.servers.says_of(&[project().id])).unwrap();
    says.into_iter().find(|its| its.environment == EnvTarget::Production).map(|its| its.say)
}

fn say_of(world: &World) -> Option<(RevisionId, u64)> {
    says(world).map(|say| (say.deploy, say.memory_mb))
}

/// A one-off command of shop's, for s1.
fn runs_a_command(world: &World, revision: &RevisionId) -> JobId {
    let id = JobId::parse("run_1").unwrap();
    let kind = JobKind::Run {
        run: id.clone(),
        project: project().id,
        revision: revision.clone(),
        environment: EnvTarget::Production,
        command: RunCommand::parse("true").unwrap(),
        server: server("s1"),
    };
    let job = Job { id: id.clone(), kind, lease: Lease::new(1, 10), created_at: world.clock.now() };
    block_on(world.jobs.enqueue(job)).unwrap();
    id
}

fn builds_again(world: &World, revision: &RevisionId) -> JobId {
    let (ours, on) = ([project()], server("s1"));
    block_on(world.builds().rebuild(&ours, &project(), revision, &on, "f1", false)).unwrap().unwrap().id
}

fn moving(phase: MovePhase, environment: EnvTarget) -> Move {
    Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: TeamId::first(),
        project: project().id,
        environment,
        from: server("s1"),
        to: server("s2"),
        memory_mb: 512,
        phase,
        cause: MoveCause::Drain,
        booked_at: Timestamp::from_millis(0),
        changed_at: Timestamp::from_millis(0),
        names_at: None,
        led_at: None,
        why: None,
    }
}

/// `AppMemoryMC.must-fail-ignored.cfg`: a deploy that went on with the figure the app has would leave 512 set aside.
#[test]
fn a_deploy_is_handed_out_with_what_its_project_says_now_where_there_is_room() {
    let (world, _) = live(4096, &[project()]);
    let (revision, job) = deployed(&world, &project(), "main");
    assert_eq!(given(&world, "2048"), Some(job));
    assert_eq!(production(&world), on("s1", 2048));
    assert_eq!(say_of(&world), Some((revision, 2048)));
}

#[test]
fn a_deploy_with_no_room_for_more_waits_and_its_server_takes_other_work_in_the_same_ask() {
    type Other = fn(&World, &RevisionId) -> JobId;
    let others: [(&str, Other); 3] = [
        ("another app's deploy", |world, _| deployed(world, &blog(), "main").1),
        ("a rebuild", builds_again),
        ("a run", runs_a_command),
    ];
    for (case, other) in others {
        let (world, live) = live(2048, &[project(), blog()]);
        deployed(&world, &project(), "main");
        let other = other(&world, &live[0]);
        assert_eq!(given(&world, "2048"), Some(other), "{case}");
        assert_eq!(given(&world, "2048"), None, "{case}: shop's waits");
        assert_eq!((production(&world), says(&world)), (on("s1", 512), None), "{case}: nothing is written");
    }
}

#[test]
fn a_deploy_that_waits_for_room_holds_up_no_new_app() {
    let (world, _) = live(2048, &[project()]);
    deployed(&world, &project(), "main");
    let (_, new) = deployed(&world, &blog(), "main");
    assert_eq!(given(&world, "4096"), Some(new), "placed on s1 and handed to it");
    let placed = block_on(world.servers.placements()).unwrap();
    assert!(placed.iter().any(|p| p.project == blog().id && p.server == server("s1")), "{placed:?}");
}

#[test]
fn the_newer_deploys_of_an_app_wait_behind_the_one_that_waits_for_room_until_the_figure_is_lowered() {
    let (world, _) = live(1024, &[project()]);
    let (older, first) = deployed(&world, &project(), "main");
    let (newer, second) = deployed(&world, &project(), "main");
    // The newest has ended, so the server would close its job, once that job were first in line.
    let (over, third) = deployed(&world, &project(), "main");
    let (failed, id) = (BuildEnd::Failed("exit 1".to_owned()), project().id);
    block_on(world.builds().deployments().finish(&id, &over, failed, Vec::new(), None, None)).unwrap();
    assert_eq!((given(&world, "2048"), given(&world, "2048")), (None, None));
    let waiting = block_on(world.jobs.waiting(&[id], world.clock.now())).unwrap();
    let waiting: Vec<JobId> = waiting.into_iter().map(|job| job.id).collect();
    assert_eq!(waiting, [first.clone(), second.clone(), third], "none goes past the oldest");
    assert_eq!(given(&world, "1024"), Some(first.clone()), "lowered to what there is room for");
    assert_eq!((production(&world), say_of(&world)), (on("s1", 1024), Some((older, 1024))));
    ends(&world, &first, BuildEnd::Ready);
    assert_eq!(given(&world, "1024"), Some(second));
    assert_eq!(say_of(&world), Some((newer, 1024)));
}

#[test]
fn a_deploy_that_needs_less_is_handed_out_and_what_is_set_aside_stays() {
    let (world, _) = live(512, &[project()]);
    let (revision, job) = deployed(&world, &project(), "main");
    assert_eq!(given(&world, "128"), Some(job));
    assert_eq!((production(&world), say_of(&world)), (on("s1", 512), Some((revision, 128))));
}

#[test]
fn a_deploy_handed_out_while_a_drain_moves_its_app_goes_on_with_what_the_app_has() {
    let (world, _) = live(8192, &[project()]);
    calls_in(&world, "s2", 8192, true);
    assert!(block_on(world.servers.book(moving(MovePhase::Booked, EnvTarget::Production))).unwrap());
    let (_, job) = deployed(&world, &project(), "main");
    assert_eq!(asks(&world, "s2", "2048"), None, "shop is live on s1, and built there until it has moved");
    assert_eq!(given(&world, "2048"), Some(job));
    assert_eq!((production(&world), says(&world)), (on("s1", 512), None));
}

#[test]
fn an_agent_from_before_figures_is_handed_the_deploy_without_room_for_the_step_up_to_its_own() {
    let world = World::new();
    calls_in(&world, "s1", 128, true);
    let (_, first) = deployed(&world, &project(), "main");
    assert_eq!(given(&world, "128"), Some(first.clone()));
    ends(&world, &first, BuildEnd::Ready);
    calls_in(&world, "s1", 128, false);
    let (_, job) = deployed(&world, &project(), "main");
    assert_eq!(given(&world, "128"), Some(job));
    assert_eq!(production(&world), on("s1", 512), "what that agent holds it to");
}

#[test]
fn an_app_with_nothing_routed_yet_that_is_moving_is_built_where_it_goes_with_what_it_has() {
    let world = World::new();
    for id in ["s1", "s2"] {
        calls_in(&world, id, 8192, true);
    }
    let (_, first) = deployed(&world, &project(), "main");
    assert_eq!(given(&world, "default"), Some(first.clone()));
    ends(&world, &first, BuildEnd::Failed("exit 1".to_owned()));
    assert!(block_on(world.servers.book(moving(MovePhase::Booked, EnvTarget::Production))).unwrap());
    let (_, job) = deployed(&world, &project(), "main");
    assert_eq!(given(&world, "2048"), None, "it is leaving s1");
    assert_eq!(asks(&world, "s2", "2048"), Some(job));
    assert_eq!((production(&world), says(&world)), (on("s1", 512), None));
}

/// A lease that ran out, and a build made again because nobody heard what became of it.
#[test]
fn a_deploy_handed_out_again_takes_what_its_project_says_by_then() {
    for reported in [false, true] {
        let (world, _) = live(4096, &[project()]);
        let (revision, job) = deployed(&world, &project(), "main");
        assert_eq!(given(&world, "1024"), Some(job.clone()));
        assert_eq!(production(&world), on("s1", 1024));
        if reported {
            // The queue ended the job, and the control plane stopped before it told the deployment.
            block_on(world.jobs.finish(&job, &server("s1"), world.clock.now(), Ok(()))).unwrap();
            block_on(world.jobs.build_again(&job, world.clock.now())).unwrap();
        } else {
            world.wait(31);
        }
        assert_eq!(given(&world, "2048"), Some(job), "reported: {reported}");
        assert_eq!((production(&world), say_of(&world)), (on("s1", 2048), Some((revision, 2048))));
    }
}

/// `Hand`, then `Lapse`: what it set aside stands, and the deploy waits.
#[test]
fn a_control_plane_that_stops_before_the_claim_leaves_a_deploy_that_the_next_ask_takes_again() {
    let (world, _) = live(4096, &[project()]);
    let (revision, job) = deployed(&world, &project(), "main");
    let wants = Wants {
        project: project().id,
        environment: EnvTarget::Production,
        server: server("s1"),
        deploy: revision.clone(),
        made_at: world.clock.now(),
        figures: shop("1024", "default").memory,
    };
    assert_eq!(
        block_on(world.servers.hand_memory(&wants, &|_| None)).unwrap().map(|handed| handed.memory_mb),
        Ok(1024)
    );
    assert_eq!(given(&world, "4096"), Some(job), "still first in line, and it reads the setting again");
    assert_eq!((production(&world), say_of(&world)), (on("s1", 4096), Some((revision, 4096))));
}

#[test]
fn a_promoted_preview_takes_productions_figure_and_a_promote_or_rollback_to_productions_own_none() {
    let (world, first) = live(8192, &[project()]);
    let (second, job) = deployed(&world, &project(), "main");
    assert_eq!(given(&world, "default"), Some(job.clone()));
    ends(&world, &job, BuildEnd::Ready);
    let (preview, job) = deployed(&world, &project(), "feature");
    let ours = [shop("2048", "1024")];
    let claims = || block_on(world.builds().claim(&server("s1"), &TeamId::first(), &ours)).unwrap();
    assert_eq!(claims().map(|given| given.id), Some(job.clone()));
    ends(&world, &job, BuildEnd::Ready);
    let promote = |id: &RevisionId| block_on(world.builds().promote(&ours, &ours[0], id)).unwrap();

    block_on(world.builds().rollback(&ours, &ours[0])).unwrap();
    assert_eq!(world.production().as_ref(), first.first());
    promote(&second);
    assert_eq!((world.production(), claims()), (Some(second), None), "neither builds anything");
    assert_eq!((production(&world), says(&world)), (on("s1", 512), None));

    world.wait(1);
    let build = promote(&preview);
    assert!(claims().is_some_and(|job| job.kind.revision() == &build.id));
    assert_eq!((production(&world), say_of(&world)), (on("s1", 2048), Some((build.id, 2048))));
    assert_eq!(set_aside(&world, EnvTarget::Preview), on("s1", 1024));
}

/// Shop says 128, which a deploy would be written down with, as the last claim here is.
#[test]
fn only_a_deploy_that_is_handed_out_changes_what_an_app_has() {
    let (world, live) = live(4096, &[project()]);
    let rebuild = builds_again(&world, &live[0]);
    assert_eq!(given(&world, "128"), Some(rebuild.clone()));
    ends(&world, &rebuild, BuildEnd::Ready);
    let run = runs_a_command(&world, &live[0]);
    assert_eq!(given(&world, "128"), Some(run));
    assert_eq!(says(&world), None, "a rebuild and a run");

    // Its deployment ended while its job waits: the job is closed as it is claimed.
    let (ended, _) = deployed(&world, &project(), "main");
    let (failed, id) = (BuildEnd::Failed("exit 1".to_owned()), project().id);
    block_on(world.builds().deployments().finish(&id, &ended, failed, Vec::new(), None, None)).unwrap();
    assert_eq!((given(&world, "128"), says(&world)), (None, None), "nothing is left to build");

    let (revision, job) = deployed(&world, &project(), "main");
    assert_eq!(given(&world, "128"), Some(job));
    assert_eq!(say_of(&world), Some((revision, 128)));
}

/// s1 hands its builds over. shop's deploy fails with its prebuild, and is not kept waiting for room it will not use.
#[test]
fn a_prebuild_changes_no_figure_and_a_deploy_whose_prebuild_failed_ends_without_room() {
    for figure in ["128", "4096"] {
        let (world, _) = live(2048, &[project()]);
        for (id, label) in [("s1", "prod"), ("s2", "build")] {
            if id == "s2" {
                let report = AgentReport { builds_ahead: true, ..AgentReport::new("0.5.0", Some(4096)) };
                block_on(world.servers.seen(&server(id), &TeamId::first(), &report, world.clock.now()))
                    .unwrap();
            }
            let labels = ServerLabel::parse_set(label).unwrap();
            assert!(block_on(world.servers.label(&TeamId::first(), &server(id), labels)).unwrap());
        }
        let (revision, _) = deployed(&world, &project(), "main");
        let ours = [shop(figure, "default")];
        let claims = |on: &str| {
            block_on(world.builds().claim_for(&server(on), &TeamId::first(), true, &ours, true)).unwrap()
        };
        assert_eq!(claims("s1").job, None, "it waits for its prebuild");
        let ahead = claims("s2").job.unwrap();
        assert!(ahead.kind.is_ahead());
        block_on(world.jobs.finish(&ahead.id, &server("s2"), world.clock.now(), Err("exit 1".to_owned())))
            .unwrap();
        assert_eq!(claims("s1").job, None);
        assert_eq!(world.status(&revision), RevisionStatus::Failed, "{figure}");
        assert_eq!((production(&world), says(&world)), (on("s1", 512), None), "{figure}");
    }
}

/// Has what is kept of shop's deploy not read back, or read again.
type Unread = fn(&World, &RevisionId, bool);

/// As a later release's rows are to this one during a rollout.
#[test]
fn a_deploy_whose_own_records_do_not_read_back_waits_and_the_next_in_line_is_handed_out() {
    let records: [(&str, Unread); 2] = [
        ("its row", |world, id, unread| world.deployments.unread(id, unread)),
        ("its app's say or move", |world, _, unread| world.servers.unread_figures(&project().id, unread)),
    ];
    for (case, unread) in records {
        let (world, _) = live(4096, &[project(), blog()]);
        let (revision, first) = deployed(&world, &project(), "main");
        let (_, second) = deployed(&world, &blog(), "main");
        unread(&world, &revision, true);
        assert_eq!((given(&world, "2048"), given(&world, "2048")), (Some(second), None), "{case}");
        let waits = block_on(world.jobs.get(&first)).unwrap().unwrap().lease;
        assert_eq!((waits.state, waits.attempts), (JobState::Queued, 0), "{case}");
        assert_eq!((production(&world), says(&world)), (on("s1", 512), None), "{case}: nothing is written");
        unread(&world, &revision, false);
        assert_eq!(given(&world, "2048"), Some(first), "{case}");
    }
}

/// What production serves is another row: a deploy goes on without it, as one that reads by itself does.
#[test]
fn a_deploy_is_handed_out_though_what_its_production_serves_does_not_read_back() {
    let (world, _) = live(4096, &[project()]);
    let (_, job) = deployed(&world, &project(), "main");
    world.deployments.unread_alias(&project().id, true);
    assert_eq!(given(&world, "2048"), Some(job));
}

#[test]
fn a_store_that_does_not_answer_for_a_deploy_fails_the_claim_and_the_deploy_waits() {
    type Fails = fn(&World, bool);
    let stores: [(&str, Fails); 2] = [
        ("deployments", |world, failing| world.deployments.fail_reads(failing)),
        ("figures", |world, failing| world.servers.fail_handing(failing)),
    ];
    for (case, fails) in stores {
        let (world, _) = live(4096, &[project(), blog()]);
        let (_, first) = deployed(&world, &project(), "main");
        deployed(&world, &blog(), "main");
        fails(&world, true);
        let ours = [shop("2048", "default"), blog()];
        let claimed = block_on(world.builds().claim(&server("s1"), &TeamId::first(), &ours));
        assert!(claimed.unwrap_err().to_string().contains("the connection was lost"), "{case}");
        fails(&world, false);
        assert_eq!(given(&world, "2048"), Some(first), "{case}");
    }
}

#[path = "builds_ended_spreads_tests.rs"]
mod ended_spreads;
