//! `Settle` in `specs/tla/AppMemory.tla`, as a deploy goes live and at a pass of the moves loop.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use weft_adapter_fakes::{
    ManualClock, MemoryDeployments, MemoryJobs, MemoryProjects, MemoryServers, SequentialIds,
};
use weft_domain::{
    AgentReport, BranchApp, BuildEnd, MemoryFigure, MemoryFigures, Move, MoveCause, MoveEvent, MoveId,
    MovePhase, NeedsPlan, Project, ProjectId, ProjectSlug, RepoRef, Revision, ServerId, Timestamp, Wants,
};
use weft_ports::{Clock, MoveStore, ServerStore};
use weft_testkit::block_on;

use super::*;
use crate::billing::PlanError;
use crate::builds::{BuildPolicy, Builds};
use crate::free_gate::{PlanGate, Turned};

/// A plan that holds every deploy back once it is told to.
#[derive(Default)]
struct Gate(AtomicBool);

impl PlanGate for &Gate {
    type Turn = ();
    async fn held(&self, _: &BranchApp) -> Result<Option<NeedsPlan>, PlanError> {
        Ok(self.0.load(Ordering::SeqCst).then_some(NeedsPlan::Lapsed))
    }
    async fn turn(&self, _: &BranchApp) -> Result<Turned<()>, PlanError> {
        let turn = self.0.load(Ordering::SeqCst).then_some(());
        Ok(Turned { turn, project: None })
    }
    async fn over(&self, (): ()) {}
    async fn told(&self, _: &BranchApp, _: NeedsPlan) -> Result<(), PlanError> {
        Ok(())
    }
}

/// shop, whose apps run on srv_1. No spread, no drain and, unless a test books one, no move.
struct World {
    jobs: MemoryJobs,
    deployments: MemoryDeployments,
    servers: MemoryServers,
    projects: MemoryProjects,
    ids: SequentialIds,
    clock: ManualClock,
    gate: Gate,
}

type BuildsOf<'a> =
    Builds<'a, MemoryJobs, MemoryDeployments, MemoryServers, SequentialIds, ManualClock, &'a Gate>;

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn shop() -> Project {
    Project {
        id: ProjectId::parse("prj_1").unwrap(),
        team: TeamId::first(),
        name: ProjectSlug::parse("shop").unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        root: None,
        access: weft_domain::AccessPolicy::default(),
        freeze: weft_domain::FreezePolicy::default(),
        memory: MemoryFigures::default(),
        firewall: weft_domain::Firewall::default(),
        production_branch: "main".to_owned(),
        branch_previews_enabled: true,
        auto_deploy: true,
        deploy_paths: Default::default(),
        worker_only: false,
        uptime_alerts_enabled: true,
        uptime_recovery_alerts: true,
        downtime_alert_delay_seconds: None,
        pause_alerts_during_deploy: None,
        imported_from: None,
        stopped: None,
        stops: 0,
        build: Default::default(),
        created_at: Timestamp::from_millis(0),
    }
}

impl World {
    fn new() -> Self {
        let (jobs, deployments, servers, projects) = Default::default();
        let (ids, clock) = (SequentialIds::default(), ManualClock::at(1_000));
        let world = Self { jobs, deployments, servers, projects, ids, clock, gate: Gate::default() };
        for id in ["srv_1", "srv_2"] {
            let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(8192)) };
            let now = world.clock.now();
            block_on(world.servers.seen(&server(id), &TeamId::first(), &report, now)).unwrap();
        }
        block_on(world.projects.create(shop())).unwrap();
        world
    }

    fn builds(&self) -> BuildsOf<'_> {
        let Self { jobs, deployments, servers, ids, clock, gate, .. } = self;
        Builds { jobs, deployments, servers, ids, clock, policy: BuildPolicy::default(), gate }
    }

    /// A deploy of `branch` that srv_1 builds, handed out with `figure` as its app's server asked for it.
    fn hands(&self, branch: &str, figure: &str) -> Job {
        self.clock.advance(Duration::from_secs(1));
        let (_, queued) = block_on(self.builds().deploy(&shop(), branch, None)).unwrap();
        let job = block_on(self.builds().claim(&server("srv_1"), &TeamId::first(), &[shop()]));
        let job = job.unwrap().unwrap();
        assert_eq!(job.id, queued.id);
        let (project, environment) = app_of(&job);
        let figure = MemoryFigure::parse(figure).unwrap();
        let wants = Wants {
            project,
            environment,
            server: server("srv_1"),
            deploy: job.kind.revision().clone(),
            made_at: job.created_at,
            figures: MemoryFigures { production: figure, previews: figure },
        };
        block_on(self.servers.hand_memory(&wants, &|_| None)).unwrap().unwrap();
        job
    }

    fn reports(&self, job: &Job, end: BuildEnd) -> RevisionStatus {
        let ended: Revision =
            block_on(self.builds().report(&job.id, &server("srv_1"), end, Vec::new(), None, None)).unwrap();
        ended.status
    }

    /// What is set aside for shop's `environment`.
    fn aside_for(&self, environment: EnvTarget) -> u64 {
        let apps = block_on(self.servers.placements()).unwrap();
        apps.iter().find(|app| app.environment == environment).unwrap().memory_mb
    }

    fn aside(&self) -> u64 {
        self.aside_for(EnvTarget::Production)
    }

    /// A pass of the moves loop: whether it changed the team's.
    fn pass(&self) -> bool {
        let Self { servers, deployments, projects, .. } = self;
        let changed = block_on(FiguresOwed { servers, deployments, projects }.settle()).unwrap();
        assert!(changed.is_empty() || changed == BTreeSet::from([TeamId::first()]));
        !changed.is_empty()
    }

    fn is_live(&self, job: &Job) -> bool {
        block_on(self.deployments.alias(&shop().id)).unwrap().current() == Some(job.kind.revision())
    }

    /// A drain books shop's production onto srv_2, with what it has.
    fn drains(&self) -> MoveId {
        let id = MoveId::parse("mov_1").unwrap();
        let drain = Move {
            id: id.clone(),
            team: TeamId::first(),
            project: shop().id,
            environment: EnvTarget::Production,
            from: server("srv_1"),
            to: server("srv_2"),
            memory_mb: self.aside(),
            phase: MovePhase::Booked,
            cause: MoveCause::Drain,
            booked_at: self.clock.now(),
            changed_at: self.clock.now(),
            names_at: None,
            led_at: None,
            why: None,
        };
        assert!(block_on(self.servers.book(drain)).unwrap());
        id
    }

    fn advances(&self, id: &MoveId, event: MoveEvent) {
        assert!(block_on(self.servers.advance(id, event, self.clock.now(), None)).unwrap());
    }
}

#[test]
fn less_is_set_aside_once_the_deploy_that_needs_less_is_live() {
    let world = World::new();
    let job = world.hands("main", "128");
    assert!(!world.pass(), "it is not live yet");
    assert_eq!(world.aside(), 512);
    assert_eq!(world.reports(&job, BuildEnd::Ready), RevisionStatus::Ready);
    assert_eq!((world.is_live(&job), world.aside()), (true, 128));
    assert!(!world.pass(), "nothing is left to do");
}

#[test]
fn nothing_changes_for_a_deploy_refused_because_its_app_was_stopped() {
    for (branch, app) in [("main", EnvTarget::Production), ("feature/login", EnvTarget::Preview)] {
        let mut world = World::new();
        world.deployments = MemoryDeployments::beside(&world.projects);
        let job = world.hands(branch, "128");
        let before = world.aside_for(app);
        world.projects.stop_project(&shop().team, &shop().name, "ana", world.clock.now(), [].into());
        assert_eq!(world.reports(&job, BuildEnd::Ready), RevisionStatus::Failed);
        assert!(!world.pass());
        assert_eq!(world.aside_for(app), before, "{branch}");
    }
}

#[test]
fn a_preview_that_is_ready_has_its_figure_set_aside() {
    let world = World::new();
    let job = world.hands("feature/login", "128");
    assert!(!world.pass(), "it is not ready yet");
    assert_eq!(world.aside_for(EnvTarget::Preview), 256);
    world.reports(&job, BuildEnd::Ready);
    assert_eq!(world.aside_for(EnvTarget::Preview), 128);
}

/// `AppMemoryMC.must-fail-late.cfg`.
#[test]
fn a_report_that_comes_twice_and_an_older_deploys_late_one_change_nothing() {
    let world = World::new();
    let (older, newer) = (world.hands("main", "128"), world.hands("main", "256"));
    world.reports(&newer, BuildEnd::Ready);
    assert_eq!(world.aside(), 256);
    world.reports(&older, BuildEnd::Ready);
    assert_eq!((world.is_live(&newer), world.aside()), (true, 256));
    let newest = world.hands("main", "1024");
    for repeated in [&newer, &older] {
        world.reports(repeated, BuildEnd::Ready);
        assert!(!world.pass());
        assert_eq!(world.aside(), 1024, "what the newest was handed");
    }
    world.reports(&newest, BuildEnd::Ready);
    assert_eq!(world.aside(), 1024);
}

#[test]
fn a_deploy_that_does_not_go_live_leaves_what_is_set_aside() {
    let failed = BuildEnd::Failed("exit 1".to_owned());
    let skipped = BuildEnd::Skipped("ignoreCommand exited 0".to_owned());
    for (end, by_plan) in [(failed, false), (skipped, false), (BuildEnd::Ready, true)] {
        let world = World::new();
        world.reports(&world.hands("main", "default"), BuildEnd::Ready);
        let job = world.hands("main", "128");
        world.gate.0.store(by_plan, Ordering::SeqCst);
        assert_ne!(world.reports(&job, end.clone()), RevisionStatus::Ready);
        assert!(!world.pass());
        assert_eq!(world.aside(), 512, "{end:?}, ended by the plan: {by_plan}");
    }
}

/// `AppMemoryMC.must-fail-booked.cfg`, its half about a deploy that goes live, and `AppMemoryMC.must-fail-once.cfg`.
#[test]
fn a_figure_that_a_move_held_up_is_set_aside_at_the_next_pass_once_the_move_is_over() {
    for (over, server_after) in [
        (vec![MoveEvent::Cancel], "srv_1"),
        (vec![MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start, MoveEvent::End], "srv_2"),
    ] {
        let world = World::new();
        let job = world.hands("main", "128");
        let id = world.drains();
        world.reports(&job, BuildEnd::Ready);
        assert!(!world.pass());
        assert_eq!((world.is_live(&job), world.aside()), (true, 512), "the target holds 512 for it");
        for event in over {
            world.advances(&id, event);
        }
        assert!(world.pass());
        let app = block_on(world.servers.placements()).unwrap().remove(0);
        assert_eq!((app.server.as_str(), app.memory_mb), (server_after, 128));
    }
}

#[test]
fn a_deploy_ready_behind_a_rollback_has_its_figure_set_aside_once_a_person_promotes_it() {
    let world = World::new();
    for _ in 0..2 {
        world.reports(&world.hands("main", "default"), BuildEnd::Ready);
    }
    let job = world.hands("main", "128");
    block_on(world.builds().deployments().rollback(&shop().id)).unwrap();
    assert_eq!(world.reports(&job, BuildEnd::Ready), RevisionStatus::Ready);
    assert!(!world.pass());
    assert_eq!((world.is_live(&job), world.aside()), (false, 512));
    block_on(world.builds().promote(&[shop()], &shop(), job.kind.revision())).unwrap();
    assert!(world.pass());
    assert_eq!((world.is_live(&job), world.aside()), (true, 128));
}

#[test]
fn a_store_that_fails_at_this_step_fails_no_report_and_the_loop_does_the_rest() {
    let world = World::new();
    let job = world.hands("main", "128");
    world.servers.fail_settling(true);
    assert_eq!(world.reports(&job, BuildEnd::Ready), RevisionStatus::Ready);
    assert!(!world.pass(), "it fails there too");
    assert_eq!((world.is_live(&job), world.aside()), (true, 512));
    world.servers.fail_settling(false);
    assert!(world.pass());
    assert_eq!(world.aside(), 128);
}

/// The queue holds a deploy's build until its team is told: a report before that, or a look at the queue, finds it.
#[test]
fn a_repeated_report_and_a_later_look_at_the_queue_take_the_step_too() {
    for by_report in [true, false] {
        let world = World::new();
        let job = world.hands("main", "128");
        world.servers.fail_settling(true);
        world.reports(&job, BuildEnd::Ready);
        world.servers.fail_settling(false);
        if by_report {
            world.reports(&job, BuildEnd::Ready);
        } else {
            world.clock.advance(Duration::from_secs(600));
            assert_eq!(block_on(world.builds().expire()).unwrap().0.len(), 1);
        }
        assert_eq!(world.aside(), 128, "by a report: {by_report}");
    }
}
