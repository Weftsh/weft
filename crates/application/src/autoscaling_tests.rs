use std::time::Duration;

use weft_adapter_fakes::{
    FakeCloud, ManualClock, MemoryActivity, MemoryClouds, MemoryDeployments, MemoryDomains, MemoryJobs,
    MemoryMetrics, MemoryProjects, MemoryServers, SequentialIds, TestSealer,
};
use weft_domain::{
    AgentReport, CloudKind, EnvTarget, Job, JobId, JobKind, Lease, Placement, Project, ProjectId,
    ProjectSlug, RepoRef, RevisionId, ServerId, Standing, TeamId, Timestamp,
};
use weft_ports::{CloudStore, ProjectStore};
use weft_testkit::block_on;

use super::*;
use crate::autoscale_turns::AnyTime;
use crate::only_builds::InBucket;
use crate::server_install::test_release;

struct World {
    team: TeamId,
    servers: MemoryServers,
    clouds: MemoryClouds,
    jobs: MemoryJobs,
    activity: MemoryActivity,
    projects: MemoryProjects,
    domains: MemoryDomains,
    metrics: MemoryMetrics,
    deployments: MemoryDeployments,
    sealer: TestSealer,
    ids: SequentialIds,
    clock: ManualClock,
    cloud: FakeCloud,
    plan: Result<Option<weft_domain::ServerCap>, weft_domain::NeedsPlan>,
}

impl World {
    /// A team's own server of `memory_mb`, and a Hetzner account Weft may make `limit` servers in.
    fn new(memory_mb: u64, limit: &str, mode: ScalingMode) -> Self {
        let world = Self {
            team: TeamId::first(),
            servers: MemoryServers::default(),
            clouds: MemoryClouds::default(),
            jobs: MemoryJobs::default(),
            activity: MemoryActivity::default(),
            projects: MemoryProjects::default(),
            domains: MemoryDomains::default(),
            metrics: MemoryMetrics::default(),
            deployments: MemoryDeployments::default(),
            sealer: TestSealer::default(),
            ids: SequentialIds::default(),
            clock: ManualClock::at(1_000_000),
            cloud: FakeCloud::for_token("provider-token"),
            plan: Ok(None),
        };
        let report = AgentReport::new("0.1.0", Some(memory_mb));
        block_on(world.servers.seen(&id("srv_own"), &TeamId::first(), &report, world.clock.now())).unwrap();
        let autoscaling = world.autoscaling();
        let clouds = autoscaling.cloud();
        block_on(clouds.connect(&world.cloud, CloudKind::Hetzner, "fra1", limit, "provider-token")).unwrap();
        block_on(clouds.set_scaling(CloudKind::Hetzner, mode)).unwrap();
        world
    }

    fn autoscaling(
        &self,
    ) -> Autoscaling<
        '_,
        MemoryServers,
        MemoryClouds,
        MemoryJobs,
        MemoryActivity,
        MemoryProjects,
        MemoryDomains,
        MemoryMetrics,
        MemoryDeployments,
        TestSealer,
        SequentialIds,
        ManualClock,
    > {
        Autoscaling {
            team: &self.team,
            servers: &self.servers,
            clouds: &self.clouds,
            jobs: &self.jobs,
            activity: &self.activity,
            projects: &self.projects,
            domains: &self.domains,
            metrics: &self.metrics,
            deployments: &self.deployments,
            bucket: Some(false),
            kept: &InBucket::NoBucket,
            published: false,
            sealer: &self.sealer,
            ids: &self.ids,
            clock: &self.clock,
            policy: ScalingPolicy::default(),
            plan: self.plan,
            stranded: &[],
            still_short: &[],
            turns: &AnyTime,
        }
    }

    /// The one entry a look wrote, if it wrote one.
    fn tick(&self) -> Option<Activity> {
        let mut looked = self.look(|_| Some(&self.cloud));
        assert!(looked.wrote.len() <= 1 && looked.failed.is_empty(), "{looked:?}");
        looked.wrote.pop()
    }

    fn look<'p>(&self, provider_for: impl Fn(CloudKind) -> Option<&'p FakeCloud>) -> LookedAfter {
        block_on(self.autoscaling().tick(provider_for, &test_release())).unwrap()
    }

    /// An app placed on the team's server, setting aside `memory_mb` there whatever room is left.
    fn place(&self, project: &str, memory_mb: u64) {
        let placement = Placement {
            project: ProjectId::parse(project).unwrap(),
            environment: EnvTarget::Production,
            server: id("srv_own"),
            memory_mb,
            placed_at: self.clock.now(),
        };
        block_on(self.servers.place_regardless(placement)).unwrap();
    }

    fn machines(&self) -> usize {
        block_on(self.cloud.list("provider-token", "weft")).unwrap().len()
    }
}

fn id(text: &str) -> ServerId {
    ServerId::parse(text).unwrap()
}

#[test]
fn adds_a_server_when_apps_set_aside_most_of_the_memory_and_says_why() {
    let world = World::new(1024, "2", ScalingMode::On);
    world.place("prj_1", 512);
    assert_eq!(world.tick(), None, "half of it is set aside: steady");
    world.place("prj_2", 400);
    let entry = world.tick().expect("it acts");
    assert!(entry.done && entry.what.starts_with("added srv_"), "{entry:?}");
    // One of the two it may make: near its limit, which the entry says once, with how to raise it.
    assert!(
        entry.what.ends_with(
            " in hetzner, near its limit: 1 of 2 servers, so one more and Weft adds no more; raise it with \
             `weft clouds limit hetzner 4`"
        ),
        "{}",
        entry.what
    );
    assert_eq!(entry.why, "apps set aside 912 of 1024 MB on active servers (89%), above 80%");
    assert_eq!(world.machines(), 1);
    assert_eq!(world.tick(), None, "the new server is booting: nothing more until it calls in");
    assert_eq!(world.machines(), 1);
}

#[test]
fn in_a_dry_run_only_says_what_it_would_do_and_says_it_once() {
    let world = World::new(1024, "2", ScalingMode::DryRun);
    world.place("prj_1", 1000);
    let entry = world.tick().expect("it says");
    assert_eq!((entry.what.as_str(), entry.done), ("would add a server in hetzner", false));
    assert_eq!(world.machines(), 0);
    assert_eq!(world.tick(), None, "the same again is not written twice");
    assert_eq!(block_on(world.activity.recent(&world.team, 10)).unwrap().len(), 1);
}

#[test]
fn holds_at_the_accounts_limit_and_says_so_once() {
    let world = World::new(1024, "1", ScalingMode::On);
    world.place("prj_1", 1000);
    let added = world.tick().unwrap();
    assert!(
        added.done
            && added.what.ends_with(
                "which brings it to its limit of 1 server: raise it with `weft clouds limit hetzner 3`"
            ),
        "{}",
        added.what
    );
    // Past the cooldown, the new server has called in, with no room either; the team's own calls on.
    world.clock.advance(Duration::from_secs(600));
    let made = block_on(world.clouds.servers(&world.team)).unwrap().remove(0);
    block_on(world.servers.seen(
        &made.id,
        &TeamId::first(),
        &AgentReport::new("0.1.0", Some(512)),
        world.clock.now(),
    ))
    .unwrap();
    block_on(world.servers.seen(
        &id("srv_own"),
        &TeamId::first(),
        &AgentReport::new("0.1.0", Some(1024)),
        world.clock.now(),
    ))
    .unwrap();
    world.place("prj_2", 900);
    let held = world.tick().expect("it says it is held");
    assert_eq!(
        (held.what.as_str(), held.done),
        ("held at the limit of 1 server in hetzner: raise it with `weft clouds limit hetzner 3`", false)
    );
    let why = "; at the limit of 1 server. srv_1 has 100% of its memory free, and nothing can move there. No app on \
               srv_own is small enough to make the two more even.";
    assert!(held.why.ends_with(why), "{}", held.why);
    assert_eq!(world.tick(), None);
    assert_eq!(world.machines(), 1);
}

impl World {
    /// A project of `team`'s, with a build waiting for a server.
    fn waiting_build(&self, team: &TeamId, project: &str) {
        self.waiting_build_of(team, project, EnvTarget::Production);
    }

    fn waiting_build_of(&self, team: &TeamId, project: &str, environment: EnvTarget) {
        let created = Project {
            id: ProjectId::parse(project).unwrap(),
            team: team.clone(),
            name: ProjectSlug::parse(&format!("app-{project}").replace('_', "-")).unwrap(),
            repo: RepoRef::parse("acme/shop").unwrap(),
            root: None,
            production_branch: "main".to_owned(),
            branch_previews_enabled: true,
            auto_deploy: true,
            worker_only: false,
            imported_from: None,
            created_at: self.clock.now(),
            ..weft_testkit::project_store::project(project, team.as_str(), "unused")
        };
        block_on(self.projects.create(created)).unwrap();
        let job = Job {
            id: JobId::parse(&format!("job_{project}")).unwrap(),
            kind: JobKind::Build {
                project: ProjectId::parse(project).unwrap(),
                revision: RevisionId::parse(&format!("rev_{project}")).unwrap(),
                repo: RepoRef::parse("acme/shop").unwrap(),
                branch: "main".to_owned(),
                environment,
                commit: None,
                root: None,
                pushed: false,
                again: None,
                ahead: false,
            },
            lease: Lease::new(3, 10),
            created_at: self.clock.now(),
        };
        block_on(self.jobs.enqueue(job)).unwrap();
    }
}

#[test]
fn adds_a_server_for_an_app_that_fits_nowhere() {
    let world = World::new(200, "2", ScalingMode::On);
    world.waiting_build(&TeamId::first(), "prj_1");
    let entry = world.tick().expect("it acts");
    assert!(entry.done, "{entry:?}");
    assert!(entry.why.starts_with("apps waiting for a server need 512 MB"), "{}", entry.why);
}

/// Room for what an app gets that sets nothing is not room for one whose project says more (decision 0257).
#[test]
fn adds_a_server_for_an_app_whose_own_memory_figure_fits_nowhere() {
    let world = World::new(4096, "2", ScalingMode::On);
    let report = AgentReport { takes_memory: true, ..AgentReport::new("0.5.0", Some(1024)) };
    block_on(world.servers.seen(&id("srv_own"), &world.team, &report, world.clock.now())).unwrap();
    world.waiting_build(&TeamId::first(), "prj_1");
    let asks = weft_domain::MemoryFigure::parse("2048").unwrap();
    let mut set = |settings: &mut weft_ports::Settings| {
        settings.memory.production = asks;
        true
    };
    block_on(world.projects.change_settings(&ProjectId::parse("prj_1").unwrap(), &mut set)).unwrap();
    let entry = world.tick().expect("it acts");
    assert!(entry.done, "{entry:?}");
    assert!(entry.why.starts_with("apps waiting for a server need 2048 MB"), "{}", entry.why);
}

/// Another team's app is never placed on this team's servers, so it is no reason to add one here: the server it adds
/// is for the warm spare alone (decision 0093), which a 200 MB server lacks.
#[test]
fn counts_no_other_teams_waiting_app_as_a_reason_to_add_a_server() {
    let world = World::new(200, "2", ScalingMode::On);
    world.waiting_build(&TeamId::parse("team_other").unwrap(), "prj_9");
    let entry = world.tick().expect("it adds a server for the warm spare");
    assert_eq!(
        entry.why,
        "apps set aside 0 of 200 MB on active servers (0%); no active server has room for another production app \
         (512 MB)"
    );
}

#[test]
fn leaves_an_account_alone_when_its_scaling_is_off() {
    let world = World::new(1024, "2", ScalingMode::Off);
    world.place("prj_1", 1000);
    assert_eq!(world.tick(), None);
    assert_eq!(world.machines(), 0);
}

impl World {
    /// A server Weft made in the account, called in with `memory_mb`.
    fn made_and_called_in(&self, memory_mb: u64) -> CloudServer {
        let (server, _) = block_on(self.autoscaling().cloud().create_server(
            &self.cloud,
            CloudKind::Hetzner,
            &test_release(),
            None,
        ))
        .unwrap();
        block_on(self.servers.seen(
            &server.id,
            &TeamId::first(),
            &AgentReport::new("0.1.0", Some(memory_mb)),
            self.clock.now(),
        ))
        .unwrap();
        server
    }

    fn standing(&self, server: &ServerId) -> Standing {
        block_on(self.servers.list(&TeamId::first()))
            .unwrap()
            .into_iter()
            .find(|r| &r.id == server)
            .unwrap()
            .standing
    }
}

#[test]
fn drains_a_server_it_made_that_runs_no_apps_and_then_destroys_it() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_and_called_in(4096);
    let drained = world.tick().expect("it acts");
    assert_eq!(drained.what, format!("draining {}, which runs no apps, to remove it", made.id));
    assert!(drained.done && drained.why.ends_with("below 30%"), "{drained:?}");
    assert_eq!(world.standing(&made.id), Standing::Draining);
    let destroyed = world.tick().expect("it acts");
    assert_eq!(destroyed.what, format!("destroyed {} in hetzner", made.id));
    assert_eq!((world.machines(), world.standing(&made.id)), (0, Standing::Retired));
    assert!(block_on(world.clouds.servers(&world.team)).unwrap().is_empty());
    assert_eq!(world.tick(), None, "the team's own server is never drained");
}

#[path = "autoscaling_accounts_tests.rs"]
mod accounts;
#[path = "autoscaling_alerts_tests.rs"]
mod alerts;
#[path = "autoscaling_edge_tests.rs"]
mod edge;
#[path = "autoscaling_evens_tests.rs"]
mod evens;
#[path = "autoscaling_evens_model_tests.rs"]
mod evens_model;
#[path = "autoscaling_load_tests.rs"]
mod load;
#[path = "autoscaling_moves_tests.rs"]
mod moves;
#[path = "autoscaling_plan_tests.rs"]
mod plan;
#[path = "autoscale_reads_tests.rs"]
mod reads;
#[path = "removing_made_tests.rs"]
mod removing_made;
#[path = "autoscaling_sizes_tests.rs"]
mod sizes;
#[path = "autoscale_stays_tests.rs"]
mod stays;
#[path = "autoscaling_told_tests.rs"]
mod told;
#[path = "autoscale_turns_tests.rs"]
mod turns;
