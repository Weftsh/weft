//! `WhereTo::nothing_for` against the claim itself (`Builds::claim_for`): what the rows say comes to nothing does.

use std::cell::Cell;

use proptest::prelude::*;
use proptest::sample::select;
use proptest::test_runner::{Config, TestRunner};
use weft_domain::{JobKind, MoveCause, MoveId, MovePhase, Rebuild, Spread, SpreadPhase, Standing};

use super::*;
use crate::Claim;

#[path = "claims_by_look_tests.rs"]
mod by_look;

const PRODUCTION: EnvTarget = EnvTarget::Production;

impl World {
    /// `srv_1` runs all but `new` and is building `blog`; `srv_2` carries `labels` and has nothing to do.
    fn at_work(bucket: bool, labels: &str) -> Self {
        let world = World { bucket, ..World::new() };
        world.builds_a("srv_1", "blog");
        world.says("srv_2", labels, X86);
        world
    }

    fn deploys(&self, name: &str, environment: EnvTarget) -> Job {
        self.clock.advance(Duration::from_millis(1));
        let branch = if environment == PRODUCTION { "main" } else { "topic" };
        block_on(self.builds().deploy(&project(name), branch, None)).unwrap().1
    }

    /// Queues the prebuild of `deploy`.
    fn ahead_of(&self, deploy: &Job) -> Job {
        block_on(self.builds().queue_ahead(deploy)).unwrap().0
    }

    /// Queues a command in `app` on `on`, or what it serves to be built again there.
    fn queues(&self, id: &str, (name, environment): (&str, EnvTarget), on: &str, is_run: bool) -> Job {
        let (id, project, server) = (JobId::parse(id).unwrap(), project(name), server(on));
        let revision = RevisionId::parse("rev_live").unwrap();
        let kind = if is_run {
            let command = RunCommand::parse("true").unwrap();
            JobKind::Run { run: id.clone(), project: project.id, revision, environment, command, server }
        } else {
            JobKind::Build {
                project: project.id,
                revision,
                repo: project.repo,
                branch: project.production_branch,
                environment,
                commit: None,
                root: None,
                pushed: false,
                again: Some(Rebuild { server, folder: id.to_string(), round: 1 }),
                ahead: false,
            }
        };
        let job = Job { id, kind, lease: Lease::new(2, 9), created_at: self.clock.now() };
        block_on(self.jobs.enqueue(job)).unwrap()
    }

    /// `id` takes `job`, unless the queue may not hand it out.
    fn leases(&self, job: &Job, id: &str) {
        let (ours, its) = (ids_of(&Self::ours()), |other: &Job| other.id == job.id);
        block_on(self.jobs.claim(&server(id), &ours, self.clock.now(), POLICY.lease, &its)).unwrap();
    }

    fn puts(&self, (name, environment): (&str, EnvTarget), on: &str) {
        let (project, placed_at) = (project(name).id, self.clock.now());
        let app = Placement { project, environment, server: server(on), memory_mb: 512, placed_at };
        block_on(self.servers.place_regardless(app)).unwrap();
    }

    fn moves(&self, (name, environment): (&str, EnvTarget), from: &str, to: &str) -> bool {
        let now = self.clock.now();
        block_on(self.servers.book(Move {
            id: MoveId::parse(&format!("mov_{name}")).unwrap(),
            team: TeamId::first(),
            project: project(name).id,
            environment,
            from: server(from),
            to: server(to),
            memory_mb: 512,
            phase: MovePhase::Booked,
            cause: MoveCause::Drain,
            booked_at: now,
            changed_at: now,
            names_at: None,
            led_at: None,
            why: None,
        }))
        .unwrap()
    }

    fn spreads(&self, name: &str, to: &str) -> bool {
        let spread = Spread {
            team: TeamId::first(),
            project: project(name).id,
            server: server(to),
            memory_mb: 512,
            phase: SpreadPhase::Starting,
            made_at: self.clock.now(),
            left_at: None,
        };
        block_on(self.servers.spread(spread, Timestamp::from_millis(0))).unwrap()
    }

    fn calls(&self, id: &str, report: &AgentReport) {
        block_on(self.servers.seen(&server(id), &TeamId::first(), report, self.clock.now())).unwrap();
    }

    /// Every job there is or was, and where the apps are.
    fn rows(&self) -> String {
        format!("{:?} {:?}", self.jobs, block_on(self.servers.placements()).unwrap())
    }

    /// Whether the rows say that `id` can be handed nothing; if they do, its claim comes to that and writes nothing.
    fn is_nothing(&self, id: &str, runs: bool) -> bool {
        let (team, ours) = (TeamId::first(), Self::ours());
        let to = block_on(self.builds().where_to(&team, &ours)).unwrap();
        let nothing = to.nothing_for(&block_on(self.queue()), self.bucket, &server(id), runs);
        if nothing {
            let before = self.rows();
            let claim = self.builds();
            let claim = block_on(claim.claim_for(&server(id), &team, self.bucket, &ours, runs)).unwrap();
            assert_eq!(claim, Claim::default(), "{id} was told that there is nothing");
            assert_eq!(self.rows(), before, "{id}'s claim had something to write");
        }
        nothing
    }
}

#[test]
fn a_preview_waits_and_no_server_takes_previews() {
    let world = World::default();
    world.says("srv_1", "prod,build", X86);
    world.deploys("shop", EnvTarget::Preview);
    assert!(world.is_nothing("srv_1", true));
    world.says("srv_1", EVERY, X86);
    assert!(!world.is_nothing("srv_1", true));
}

#[test]
fn an_app_is_too_large_for_every_server() {
    let world = World::default();
    for id in ["srv_1", "srv_2"] {
        world.calls(id, &AgentReport::new("0.1.0", Some(100)));
    }
    world.deploy("shop");
    assert!(world.is_nothing("srv_1", true) && world.is_nothing("srv_2", true));
}

#[test]
fn twenty_deploys_wait_for_a_server_at_work_and_there_is_no_bucket() {
    let mut world = World::at_work(false, EVERY);
    for name in ["shop", "docs"].repeat(10) {
        world.deploy(name);
    }
    assert!(world.is_nothing("srv_2", true));
    world.bucket = true;
    assert!(!world.is_nothing("srv_2", true), "it builds one ahead (`BuildServers.tla`)");
    assert!(world.asks("srv_2").unwrap().kind.is_ahead());
}

#[test]
fn a_newer_deploy_waits_for_the_older_one_that_is_being_built() {
    let world = World::at_work(true, EVERY);
    world.deploy("blog");
    assert!(world.is_nothing("srv_2", true));
}

#[test]
fn a_rebuild_and_a_command_are_for_one_server() {
    let world = World::at_work(true, EVERY);
    let rebuild = world.queues("job_again", ("shop", PRODUCTION), "srv_2", false);
    assert!(world.is_nothing("srv_3", true));
    assert!(!world.is_nothing("srv_2", true));
    world.leases(&rebuild, "srv_2");
    world.queues("job_run", ("shop", PRODUCTION), "srv_3", true);
    assert!(world.is_nothing("srv_2", true));
    assert!(world.is_nothing("srv_3", false), "its agent takes no commands");
    assert!(!world.is_nothing("srv_3", true));
}

/// `must-fail-busy` of `PlacementAtWorkMC`: the server that is not at work has to ask, or the app waits for ever.
#[test]
fn a_new_app_is_for_the_server_that_is_not_at_work() {
    let world = World::at_work(false, "prod");
    world.says("srv_3", "preview", X86);
    world.deploy("new");
    assert!(world.is_nothing("srv_3", true));
    assert!(!world.is_nothing("srv_2", true));
    assert_eq!(world.asks("srv_2").unwrap().kind.app().0, &project("new").id);
}

#[test]
fn a_new_app_goes_past_the_room_a_move_or_a_spread_holds() {
    for what in ["a move", "a spread"] {
        let world = World::new();
        world.clock.advance(Duration::from_millis(1));
        world.says("srv_2", EVERY, X86);
        world.says("srv_3", EVERY, X86);
        world.calls("srv_3", &AgentReport::new("0.1.0", Some(3800)));
        world.deploy("new");
        assert!(world.is_nothing("srv_3", true), "srv_2 has more free");
        let held = match what {
            "a move" => world.moves(("shop", PRODUCTION), "srv_1", "srv_2"),
            _ => world.spreads("shop", "srv_2"),
        };
        assert!(held, "{what}");
        assert!(!world.is_nothing("srv_3", true), "{what} holds room on srv_2");
        assert_eq!(world.asks("srv_3").unwrap().kind.app().0, &project("new").id);
    }
}

#[test]
fn a_prebuild_queued_while_there_was_a_bucket_is_handed_out_without_one() {
    let world = World::new();
    world.says("srv_1", "prod", X86);
    world.says("srv_2", "build", X86);
    let ahead = world.ahead_of(&world.deploys("shop", PRODUCTION));
    assert!(!world.is_nothing("srv_2", true));
    assert_eq!(world.asks("srv_2").unwrap().id, ahead.id);
}

#[test]
fn an_app_on_the_move_and_a_prebuild_nobody_needs_are_the_claims_to_judge() {
    let world = World::at_work(true, "prod");
    let shop = world.deploys("shop", PRODUCTION);
    assert!(world.is_nothing("srv_2", true), "it builds for nobody");
    assert!(world.moves(("shop", PRODUCTION), "srv_1", "srv_2"));
    assert!(!world.is_nothing("srv_2", true));
    world.ahead_of(&shop);
    world.leases(&shop, "srv_1");
    let before = world.rows();
    assert!(!world.is_nothing("srv_2", true));
    assert_eq!(world.asks("srv_2"), None);
    assert_ne!(world.rows(), before, "the claim closed the prebuild");
}

/// What became of a job: it waits, a server let its lease run out, or a server holds it.
#[derive(Debug, Clone, Copy)]
enum Fate {
    Waits,
    Lapsed(usize),
    Leased(usize),
}

#[derive(Debug, Clone)]
enum Work {
    /// With what became of its prebuild, when it has one.
    Deploy(Option<Fate>),
    /// A command for a server, or else a rebuild.
    OnlyFor(usize, bool),
}

/// A server's labels, what its agent says, and whether it is draining and offline.
type Made = (&'static str, AgentReport, bool, bool);
/// An app's environment, the server it is on, and another that it moves (`true`) or spreads to.
type MadeApp = (EnvTarget, Option<usize>, Option<(bool, usize)>);
/// Whether there is a bucket; the servers, the apps and the jobs, each with the app it is of.
type Worlds = (bool, Vec<Made>, Vec<MadeApp>, Vec<(usize, Work, Fate)>);

const NAMES: [&str; 3] = ["shop", "blog", "docs"];
const IDS: [&str; 3] = ["srv_1", "srv_2", "srv_3"];

fn worlds() -> impl Strategy<Value = Worlds> {
    let fate = || {
        let (lapsed, leased) = ((0..3usize).prop_map(Fate::Lapsed), (0..3usize).prop_map(Fate::Leased));
        prop_oneof![3 => Just(Fate::Waits), 1 => lapsed, 2 => leased]
    };
    let chance = prop::bool::weighted;
    let labels = select(vec![EVERY, EVERY, "prod", "prod,preview", "preview", "build"]);
    let memory = select(vec![None, Some(300), Some(1100), Some(2100), Some(4096)]);
    let arch = select(vec![X86, X86, ARM, None]);
    let report =
        (memory, arch, chance(0.85), any::<bool>()).prop_map(|(memory, arch, builds_ahead, takes)| {
            AgentReport { arch, builds_ahead, takes_memory: takes, ..AgentReport::new("0.1.0", memory) }
        });
    let servers = prop::collection::vec((labels, report, chance(0.15), chance(0.15)), 1..=3);
    let environment = select(vec![PRODUCTION, PRODUCTION, EnvTarget::Preview]);
    let home = prop::option::weighted(0.7, 0..3usize);
    let app = (environment, home, prop::option::weighted(0.3, (any::<bool>(), 0..3usize)));
    let work = prop_oneof![
        4 => prop::option::weighted(0.4, fate()).prop_map(Work::Deploy),
        1 => (0..3usize, any::<bool>()).prop_map(|(on, is_run)| Work::OnlyFor(on, is_run)),
    ];
    let jobs = prop::collection::vec((0..3usize, work, fate()), 1..5);
    (any::<bool>(), servers, prop::collection::vec(app, 3), jobs)
}

fn made((bucket, servers, apps, jobs): &Worlds) -> World {
    let world = World { bucket: *bucket, ..World::default() };
    let on = |n: usize| IDS[n % servers.len()];
    for ((labels, report, ..), id) in servers.iter().zip(IDS) {
        world.says(id, labels, X86);
        world.calls(id, report);
    }
    for ((environment, home, other), name) in apps.iter().zip(NAMES) {
        let Some(home) = home.map(on) else { continue };
        world.puts((name, *environment), home);
        // The store refuses one that a server has no room for: the app then stays as it is.
        match other.map(|(moves, to)| (moves, on(to))) {
            Some((true, to)) if to != home => drop(world.moves((name, *environment), home, to)),
            Some((false, to)) => drop(world.spreads(name, to)),
            _ => {}
        }
    }
    let mut fates = Vec::new();
    for (n, (app, work, fate)) in jobs.iter().enumerate() {
        let (name, environment) = (NAMES[*app], apps[*app].0);
        match work {
            Work::Deploy(ahead) => {
                let deploy = world.deploys(name, environment);
                fates.extend(ahead.map(|its| (world.ahead_of(&deploy), its)));
                fates.push((deploy, *fate));
            }
            Work::OnlyFor(to, is_run) => {
                let job = world.queues(&format!("job_only_{n}"), (name, environment), on(*to), *is_run);
                fates.push((job, *fate));
            }
        }
    }
    for (job, fate) in &fates {
        if let Fate::Lapsed(by) = fate {
            world.leases(job, on(*by));
        }
    }
    world.clock.advance(weft_domain::OFFLINE_AFTER);
    for ((_, report, draining, offline), id) in servers.iter().zip(IDS) {
        if !offline {
            world.calls(id, report);
        }
        if *draining {
            let (from, to) = (Standing::Active, Standing::Draining);
            block_on(world.servers.stand(&server(id), from, to, false)).unwrap();
        }
    }
    for (job, fate) in &fates {
        if let Fate::Leased(by) = fate {
            world.leases(job, on(*by));
        }
    }
    world
}

/// The claim is what `Placement.tla` and `BuildServers.tla` hold to handing out what somebody may take. A wrong "nothing"
/// would keep a server from asking for it.
#[test]
fn whatever_the_world_a_server_told_nothing_is_handed_nothing() {
    let (all, told) = (Cell::new(0_u32), Cell::new(0_u32));
    let config = Config { cases: 1500, failure_persistence: None, ..Config::default() };
    let run = TestRunner::new(config).run(&(worlds(), prop::bool::weighted(0.8)), |(world, runs)| {
        // A claim changes the world, so each server asks in one of its own.
        let is_told = |id: &str| {
            let world = made(&world);
            !block_on(world.queue()).waiting.is_empty() && world.is_nothing(id, runs)
        };
        let told_here = IDS.iter().take(world.1.len()).filter(|id| is_told(id)).count();
        all.set(all.get() + 1);
        told.set(told.get() + u32::from(told_here > 0));
        Ok(())
    });
    run.unwrap();
    assert!(told.get() * 10 >= all.get(), "only {} of {} worlds had a nothing", told.get(), all.get());
}
