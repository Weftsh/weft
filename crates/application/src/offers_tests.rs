use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryDeployments, MemoryJobs, MemoryServers, SequentialIds};
use weft_domain::{
    AgentReport, BuildEnd, EnvTarget, Project, ProjectSlug, RepoRef, RunCommand, ServerLabel, Timestamp,
};
use weft_testkit::block_on;

use super::*;
use crate::Claim;
use crate::builds::BuildPolicy;
use crate::free_gate::Unbilled;

const POLICY: BuildPolicy = BuildPolicy { lease: Duration::from_secs(30), max_attempts: 2, max_renewals: 10 };

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn project(name: &str) -> Project {
    Project {
        id: ProjectId::parse(&format!("prj_{name}")).unwrap(),
        team: TeamId::first(),
        name: ProjectSlug::parse(name).unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        root: None,
        access: weft_domain::AccessPolicy::default(),
        freeze: weft_domain::FreezePolicy::default(),
        memory: weft_domain::MemoryFigures::default(),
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

/// One team's servers and its projects `a`, `b` and `c`. Every deploy is a millisecond later than the one before.
#[derive(Default)]
struct World {
    jobs: MemoryJobs,
    deployments: MemoryDeployments,
    servers: MemoryServers,
    ids: SequentialIds,
    clock: ManualClock,
    bucket: bool,
}

impl World {
    fn with(servers: &[(&str, &str, u64)]) -> Self {
        let world = Self { bucket: true, ..Self::default() };
        for (id, labels, memory_mb) in servers {
            let builds_ahead = *labels == "build";
            let report = AgentReport { builds_ahead, ..AgentReport::new("0.1.0", Some(*memory_mb)) };
            block_on(world.servers.seen(&server(id), &TeamId::first(), &report, world.clock.now())).unwrap();
            let labels = ServerLabel::parse_set(labels).unwrap();
            block_on(world.servers.label(&TeamId::first(), &server(id), labels)).unwrap();
        }
        world
    }

    fn builds(
        &self,
    ) -> Builds<'_, MemoryJobs, MemoryDeployments, MemoryServers, SequentialIds, ManualClock, Unbilled> {
        Builds {
            jobs: &self.jobs,
            deployments: &self.deployments,
            servers: &self.servers,
            ids: &self.ids,
            clock: &self.clock,
            policy: POLICY,
            gate: Unbilled,
        }
    }

    fn deploy(&self, name: &str) {
        self.clock.advance(Duration::from_millis(1));
        block_on(self.builds().deploy(&project(name), "main", None)).unwrap();
    }

    fn ours() -> [Project; 3] {
        ["a", "b", "c"].map(project)
    }

    fn asks(&self, id: &str) -> Claim {
        block_on(self.builds().claim_for(&server(id), &TeamId::first(), self.bucket, &Self::ours(), true))
            .unwrap()
    }

    fn ends(&self, job: &Job, id: &str) {
        let end = BuildEnd::Ready;
        block_on(self.builds().report(&job.id, &server(id), end, Vec::new(), None, None)).unwrap();
    }

    /// Where each project's production is placed, by the project's name.
    fn placed(&self) -> Vec<(String, String)> {
        let mut placed: Vec<_> = block_on(self.servers.placements())
            .unwrap()
            .into_iter()
            .map(|p| (p.project.as_str().replace("prj_", ""), p.server.to_string()))
            .collect();
        placed.sort();
        placed
    }

    fn planned(&self, name: &str) -> ServerId {
        let plan = block_on(self.builds().plan(&project(name), "main", None, &Self::ours())).unwrap();
        plan.server.unwrap()
    }
}

fn on(placed: &[(&str, &str)]) -> Vec<(String, String)> {
    placed.iter().map(|(app, server)| ((*app).to_owned(), (*server).to_owned())).collect()
}

/// The project whose job a claim handed out.
fn of(claim: &Claim) -> Option<String> {
    claim.job.as_ref().map(|job| job.kind.app().0.as_str().replace("prj_", ""))
}

/// `Placement.tla`'s `PlacementAtWorkMC`, walked: three new apps of two builds each, one server that ends each of its jobs
/// and a bigger one that never ends one, asking in every order. Each app has a build claimed in the end, on one server
/// only, and the claim that places an app hands out that app's build.
#[test]
fn every_new_app_is_built_whatever_the_order_two_servers_ask_in_while_one_never_ends_its_job() {
    const ASKS: usize = 7;
    for order in 0..1_u32 << ASKS {
        let world = World::with(&[("srv_big", "prod,preview,build", 8192), ("srv_small", "prod", 4096)]);
        for name in ["a", "b", "c", "a", "b", "c"] {
            world.deploy(name);
        }
        let mut stuck = false;
        let mut built: BTreeSet<(String, String)> = BTreeSet::new();
        // The walk's own order first. Then the big server, which asks as long as it is not at work, and the one that
        // comes back, until there is nothing for it.
        let asks = (0..ASKS).map(|n| order >> n & 1 == 1).chain([true]).chain([false; 6]);
        for big in asks {
            let id = if big { "srv_big" } else { "srv_small" };
            if big && stuck {
                continue;
            }
            let before = world.placed();
            let claim = world.asks(id);
            let new: Vec<_> = world.placed().into_iter().filter(|p| !before.contains(p)).collect();
            assert!(new.len() <= 1, "{order:b}: one claim placed {new:?}");
            if let Some((app, _)) = new.first() {
                assert_eq!(
                    of(&claim).as_ref(),
                    Some(app),
                    "{order:b}: it hands out the build of what it placed"
                );
            }
            if let Some(job) = &claim.job {
                built.insert((of(&claim).unwrap(), id.to_owned()));
                stuck |= big;
                if !big {
                    world.ends(job, id);
                }
            }
        }
        let built: Vec<_> = built.into_iter().collect();
        assert_eq!(built, world.placed(), "{order:b}: each app is built where it is placed");
        assert_eq!(built.len(), 3, "{order:b}: every app has had a build claimed: {built:?}");
    }
}

#[test]
fn a_server_takes_its_own_older_deploy_first_and_a_new_app_when_that_is_the_older() {
    let world = World::with(&[("srv_1", "prod,preview,build", 8192)]);
    world.deploy("a");
    world.ends(&world.asks("srv_1").job.unwrap(), "srv_1");
    world.deploy("a");
    world.deploy("b");
    world.deploy("a");
    let own = world.asks("srv_1");
    assert_eq!((of(&own).as_deref(), own.new_app_waits), (Some("a"), true));
    assert_eq!(world.placed(), on(&[("a", "srv_1")]), "b has no server yet");
    world.ends(&own.job.unwrap(), "srv_1");
    let new = world.asks("srv_1");
    assert_eq!((of(&new).as_deref(), new.new_app_waits), (Some("b"), false), "older than a's third deploy");
}

/// A job closed with no work does not count as one the server is handed: the new app behind it is placed in the same claim.
#[test]
fn places_a_new_app_once_an_older_job_was_closed_with_no_work() {
    let world = World::with(&[("srv_app", "prod", 8192), ("srv_build", "build", 4096)]);
    world.deploy("a");
    assert_eq!(world.asks("srv_app").job, None);
    let ahead = world.asks("srv_build").job.unwrap();
    let failed = BuildEnd::Failed("exit 1".to_owned());
    block_on(world.builds().report(&ahead.id, &server("srv_build"), failed, Vec::new(), None, None)).unwrap();
    world.deploy("b");
    let claim = world.asks("srv_app");
    assert_eq!((claim.job, claim.queued_ahead), (None, true), "b is built ahead");
    assert_eq!(world.placed(), on(&[("a", "srv_app"), ("b", "srv_app")]));
}

/// Decision 0247's second step: a server that waits for a prebuild comes after one with nothing to do, also as it asks
/// itself, and is still given one new app with each claim when no other takes it.
#[test]
fn a_server_that_waits_for_a_prebuild_is_given_a_new_app_only_when_no_idle_one_takes_it() {
    let servers = [("srv_app", "prod", 8192), ("srv_build", "build", 4096), ("srv_2", "prod", 1024)];
    let world = World::with(&servers);
    world.deploy("a");
    world.deploy("b");
    assert!(world.asks("srv_app").queued_ahead);
    assert_eq!(world.planned("b"), server("srv_2"));
    assert_eq!(world.asks("srv_app"), Claim::default(), "b goes to srv_2, and nobody is woken for nothing");
    assert_eq!(of(&world.asks("srv_build")).as_deref(), Some("a"), "the prebuild runs now");
    assert_eq!(world.asks("srv_app"), Claim::default());
    assert!(world.asks("srv_2").queued_ahead);
    assert_eq!(world.placed(), on(&[("a", "srv_app"), ("b", "srv_2")]));

    let world = World::with(&servers[..2]);
    world.deploy("a");
    world.deploy("b");
    for placed in 1..=2 {
        assert!(world.asks("srv_app").queued_ahead);
        assert_eq!(world.placed().len(), placed, "one with each claim");
    }
    assert_eq!(world.asks("srv_app"), Claim::default());
}

/// A run, a rebuild and a prebuild are jobs as a deploy's build is: a server that holds one is at work.
#[test]
fn a_server_that_holds_a_run_or_a_prebuild_is_at_work_until_its_lease_runs_out() {
    let world = World::with(&[("srv_big", "prod,build", 8192), ("srv_2", "prod", 1024)]);
    world.clock.advance(Duration::from_millis(1));
    let id = JobId::parse("run_1").unwrap();
    let run = weft_domain::JobKind::Run {
        run: id.clone(),
        project: project("a").id,
        revision: weft_domain::RevisionId::parse("rev_1").unwrap(),
        environment: EnvTarget::Production,
        command: RunCommand::parse("true").unwrap(),
        server: server("srv_big"),
    };
    let lease = weft_domain::Lease::new(1, 10);
    block_on(world.jobs.enqueue(Job { id, kind: run, lease, created_at: world.clock.now() })).unwrap();
    assert_eq!(world.planned("b"), server("srv_big"), "a job that only waits for it is no work yet");
    world.deploy("b");
    let given = world.asks("srv_big");
    assert!(given.job.unwrap().kind.is_run() && given.new_app_waits, "its run is older than b's deploy");
    assert_eq!(world.planned("b"), server("srv_2"));
    world.clock.advance(Duration::from_secs(30));
    assert_eq!(world.planned("b"), server("srv_big"), "it was quiet for the whole lease");
}

#[test]
fn an_app_that_is_placed_stays_where_it_is_while_its_server_is_at_work() {
    let world = World::with(&[("srv_big", "prod,preview,build", 8192), ("srv_2", "prod", 1024)]);
    world.deploy("a");
    world.ends(&world.asks("srv_big").job.unwrap(), "srv_big");
    world.deploy("b");
    assert_eq!(of(&world.asks("srv_big")).as_deref(), Some("b"));
    world.deploy("a");
    assert_eq!(world.asks("srv_2"), Claim::default(), "a is srv_big's, and waits for it");
    assert_eq!(world.planned("a"), server("srv_big"));
}
