use std::time::Duration;

use weft_adapter_fakes::{
    FakeCloud, ManualClock, MemoryActivity, MemoryClouds, MemoryDeployments, MemoryDomains, MemoryJobs,
    MemoryMetrics, MemoryProjects, MemoryServers, SequentialIds, TestSealer,
};
use weft_domain::{
    AgentReport, CloudKind, EnvTarget, JobId, JobKind, Lease, Placement, Project, ProjectSlug, RepoRef,
    RevisionId, ServerId, Standing, TeamId,
};
use weft_ports::ProjectStore;
use weft_testkit::block_on;

use super::*;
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
    plan: Result<(), weft_domain::NeedsPlan>,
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
            plan: Ok(()),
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
            published: false,
            sealer: &self.sealer,
            ids: &self.ids,
            clock: &self.clock,
            policy: ScalingPolicy::default(),
            plan: self.plan,
            stranded: &[],
        }
    }

    fn tick(&self) -> Option<Activity> {
        block_on(self.autoscaling().tick(|_| Some(&self.cloud), &test_release())).unwrap()
    }

    /// An app placed on the team's server, setting aside `memory_mb` there.
    fn place(&self, project: &str, memory_mb: u64) {
        let placement = Placement {
            project: ProjectId::parse(project).unwrap(),
            environment: EnvTarget::Production,
            server: id("srv_own"),
            memory_mb,
            placed_at: self.clock.now(),
        };
        block_on(self.servers.place(placement)).unwrap();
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

/// A team that needs the plan for a third server is told so once, and nothing is made in its cloud.
#[test]
fn holds_back_a_server_the_teams_plan_does_not_cover_and_says_so_once() {
    let mut world = World::new(1024, "4", ScalingMode::On);
    world.plan = Err(weft_domain::NeedsPlan::ThirdServer);
    world.place("prj_1", 1000);
    let entry = world.tick().expect("it says");
    assert_eq!(
        (entry.what.as_str(), entry.done),
        (
            "held back from adding a server in hetzner: A third server needs a plan: $5 a month with 2 servers, $3 \
             for each after (weft billing checkout)",
            false
        )
    );
    assert_eq!(world.machines(), 0);
    assert_eq!(world.tick(), None, "the same again is not written twice");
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
    assert!(held.why.ends_with("at the limit of 2 servers"), "{}", held.why);
    assert_eq!(world.tick(), None);
    assert_eq!(world.machines(), 1);
}

impl World {
    /// A project of `team`'s, with a build waiting for a server.
    fn waiting_build(&self, team: &TeamId, project: &str) {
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
                revision: RevisionId::parse("rev_1").unwrap(),
                repo: RepoRef::parse("acme/shop").unwrap(),
                branch: "main".to_owned(),
                environment: weft_domain::EnvTarget::Production,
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

#[test]
fn removes_by_hand_only_a_server_on_which_no_app_is_placed() {
    let world = World::new(4096, "2", ScalingMode::Off);
    let busy = world.made_and_called_in(2048);
    let placement = Placement {
        project: ProjectId::parse("prj_1").unwrap(),
        environment: EnvTarget::Preview,
        server: busy.id.clone(),
        memory_mb: 256,
        placed_at: world.clock.now(),
    };
    block_on(world.servers.place(placement)).unwrap();
    let refused = block_on(world.autoscaling().remove(&world.cloud, &busy));
    assert_eq!(refused, Err(AutoscaleError::RunsApps { server: busy.id.to_string(), apps: 1 }));
    assert_eq!(world.standing(&busy.id), Standing::Active, "it goes back to work");
    let idle = world.made_and_called_in(2048);
    block_on(world.autoscaling().remove(&world.cloud, &idle)).unwrap();
    assert_eq!((world.machines(), world.standing(&idle.id)), (1, Standing::Retired));
}

/// `specs/tla/ServerLifecycle.tla`, `must-fail-nodeadline`: a machine whose first boot never calls in.
#[test]
fn gives_up_on_a_server_whose_agent_never_calls_in_then_destroys_it() {
    let world = World::new(4096, "2", ScalingMode::On);
    let autoscaling = world.autoscaling();
    let clouds = autoscaling.cloud();
    let (made, _) =
        block_on(clouds.create_server(&world.cloud, CloudKind::Hetzner, &test_release())).unwrap();
    assert_eq!(world.tick(), None, "booting: the autoscaler waits for it");
    world.clock.advance(weft_domain::BOOT_DEADLINE);
    let given_up = world.tick().expect("it acts");
    assert_eq!(given_up.what, format!("gave up on {}", made.id));
    assert!(given_up.why.contains("never called in within 15 minutes"), "{given_up:?}");
    assert_eq!(world.standing(&made.id), Standing::Retired);
    let destroyed = world.tick().expect("it acts");
    assert_eq!(destroyed.what, format!("destroyed {} in hetzner", made.id));
    assert_eq!(world.machines(), 0);
    assert!(
        block_on(world.clouds.servers(&world.team)).unwrap().is_empty(),
        "and nothing holds the autoscaler any more"
    );
}

#[test]
fn keeps_a_server_whose_agent_calls_in_however_late() {
    let world = World::new(4096, "2", ScalingMode::On);
    let autoscaling = world.autoscaling();
    let clouds = autoscaling.cloud();
    let (made, _) =
        block_on(clouds.create_server(&world.cloud, CloudKind::Hetzner, &test_release())).unwrap();
    world.clock.advance(weft_domain::BOOT_DEADLINE);
    block_on(world.servers.seen(
        &made.id,
        &TeamId::first(),
        &AgentReport::new("0.1.0", Some(4096)),
        world.clock.now(),
    ))
    .unwrap();
    let next = world.tick();
    assert!(next.as_ref().is_none_or(|e| !e.what.starts_with("gave up")), "{next:?}");
    assert_eq!(world.machines(), 1);
}

#[path = "autoscaling_alerts_tests.rs"]
mod alerts;
#[path = "autoscaling_load_tests.rs"]
mod load;
#[path = "autoscaling_moves_tests.rs"]
mod moves;
