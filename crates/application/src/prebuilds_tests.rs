use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryDeployments, MemoryJobs, MemoryServers, SequentialIds};
use weft_domain::{
    AgentReport, BuildEnd, Job, JobState, Project, ProjectId, ProjectSlug, RepoRef, RevisionId,
    RevisionStatus, ServerId, ServerLabel, TeamId, Timestamp,
};
use weft_ports::{Clock, DeploymentStore, JobQueue, ServerStore};
use weft_testkit::block_on;

use crate::Claim;
use crate::builds::{BuildPolicy, Builds};
use crate::free_gate::Unbilled;

/// The app's server (`srv_app`, labelled `prod` and `preview`) and the build server (`srv_build`, labelled `build`).
struct World {
    jobs: MemoryJobs,
    deployments: MemoryDeployments,
    servers: MemoryServers,
    ids: SequentialIds,
    clock: ManualClock,
    bucket: bool,
}

const POLICY: BuildPolicy = BuildPolicy { lease: Duration::from_secs(30), max_attempts: 2, max_renewals: 10 };

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn project() -> Project {
    Project {
        id: ProjectId::parse("prj_1").unwrap(),
        team: TeamId::first(),
        name: ProjectSlug::parse("shop").unwrap(),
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

impl World {
    /// Both servers called in just now, with a bucket.
    fn new() -> Self {
        let world = Self {
            jobs: MemoryJobs::default(),
            deployments: MemoryDeployments::default(),
            servers: MemoryServers::default(),
            ids: SequentialIds::default(),
            clock: ManualClock::at(0),
            bucket: true,
        };
        world.calls_in("srv_app", "prod,preview", false);
        world.calls_in("srv_build", "build", true);
        world
    }

    fn calls_in(&self, id: &str, labels: &str, builds_ahead: bool) {
        let report = AgentReport { builds_ahead, ..AgentReport::new("0.1.0", Some(4096)) };
        block_on(self.servers.seen(&server(id), &TeamId::first(), &report, self.clock.now())).unwrap();
        let labels = ServerLabel::parse_set(labels).unwrap();
        block_on(self.servers.label(&TeamId::first(), &server(id), labels)).unwrap();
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

    fn asks(&self, id: &str) -> Claim {
        block_on(self.builds().claim_for(&server(id), &TeamId::first(), self.bucket, &[project()], true))
            .unwrap()
    }

    fn deploy(&self) -> RevisionId {
        block_on(self.builds().deploy(&project(), "main", Some("a".repeat(40)))).unwrap().0.id
    }

    fn report(&self, job: &Job, id: &str, end: BuildEnd) -> RevisionStatus {
        block_on(self.builds().report(&job.id, &server(id), end, Vec::new(), None, None)).unwrap().status
    }

    fn revision(&self, revision: &RevisionId) -> weft_domain::Revision {
        block_on(self.deployments.revision(&project().id, revision)).unwrap().unwrap()
    }

    fn wait(&self, seconds: u64) {
        self.clock.advance(Duration::from_secs(seconds));
    }
}

#[test]
fn a_build_server_builds_ahead_and_the_apps_server_takes_its_job_once_it_is_done() {
    let world = World::new();
    let revision = world.deploy();
    let asked = world.asks("srv_app");
    assert_eq!(asked.job, None, "its job waits for the prebuild");
    assert!(asked.queued_ahead, "a prebuild was queued, which the build server is to hear of");
    let ahead = world.asks("srv_build").job.expect("the build server takes the prebuild");
    assert!(ahead.kind.is_ahead());
    assert_eq!(ahead.kind.revision(), &revision);
    assert_eq!(world.asks("srv_app").job, None, "still waiting while it builds");
    assert_eq!(world.report(&ahead, "srv_build", BuildEnd::Ready), RevisionStatus::Building, "not ready yet");
    let claim = world.asks("srv_app");
    assert!(claim.built_ahead, "its release command ran as it was built ahead");
    let deploy = claim.job.expect("now the app's server takes its job");
    assert!(deploy.kind.is_deploy());
    assert_eq!(world.report(&deploy, "srv_app", BuildEnd::Ready), RevisionStatus::Ready);
    assert_eq!(
        block_on(world.servers.placements()).unwrap()[0].server,
        server("srv_app"),
        "the app runs there"
    );
}

#[test]
fn a_prebuild_that_fails_fails_the_deploy_and_the_apps_server_builds_nothing() {
    let world = World::new();
    let revision = world.deploy();
    world.asks("srv_app");
    let ahead = world.asks("srv_build").job.unwrap();
    let failed = BuildEnd::Failed("npm run build exited with 1".to_owned());
    assert_eq!(world.report(&ahead, "srv_build", failed), RevisionStatus::Failed);
    let found = world.revision(&revision);
    assert_eq!(found.failure.as_deref(), Some("built on srv_build: npm run build exited with 1"));
    assert_eq!(world.asks("srv_app").job, None, "its job is closed with no work");
    assert!(
        block_on(world.jobs.waiting(&[project().id], world.clock.now())).unwrap().is_empty(),
        "nothing is left waiting"
    );
}

#[test]
fn a_prebuild_its_rules_skip_skips_the_deploy() {
    let world = World::new();
    let revision = world.deploy();
    world.asks("srv_app");
    let ahead = world.asks("srv_build").job.unwrap();
    let skipped = BuildEnd::Skipped("ignoreCommand exited with 0".to_owned());
    assert_eq!(world.report(&ahead, "srv_build", skipped), RevisionStatus::Skipped);
    assert_eq!(world.asks("srv_app").job, None);
    assert_eq!(world.revision(&revision).status, RevisionStatus::Skipped);
    assert!(block_on(world.jobs.waiting(&[project().id], world.clock.now())).unwrap().is_empty());
}

#[test]
fn a_build_server_that_goes_quiet_is_tried_again_then_the_deploy_fails() {
    let world = World::new();
    let revision = world.deploy();
    world.asks("srv_app");
    world.asks("srv_build").job.unwrap();
    world.wait(31);
    world.calls_in("srv_build", "build", true);
    world.asks("srv_build").job.expect("its last attempt");
    world.wait(31);
    world.calls_in("srv_app", "prod,preview", false);
    world.calls_in("srv_build", "build", true);
    let asked = world.asks("srv_app");
    assert_eq!(asked.job, None, "the prebuild ran out, and its job is closed");
    let told =
        asked.ended.0.iter().all(|ended| ended.id == revision && ended.status == RevisionStatus::Failed);
    assert!(told && !asked.ended.0.is_empty(), "whoever asked is told what failed: {:?}", asked.ended);
    world.wait(60);
    let again = block_on(world.builds().expire()).unwrap().0;
    assert!(again.iter().any(|ended| ended.id == revision), "and held until its team is: {again:?}");
    let found = world.revision(&revision);
    assert_eq!(found.status, RevisionStatus::Failed);
    assert_eq!(found.failure.as_deref(), Some("the build server stopped responding on every attempt"));
}

#[test]
fn with_no_build_server_online_the_apps_server_builds_it_itself() {
    let world = World::new();
    world.deploy();
    world.asks("srv_app");
    world.wait(61);
    world.calls_in("srv_app", "prod,preview", false);
    let claim = world.asks("srv_app");
    assert!(!claim.built_ahead, "nothing of it was built, so its release command has yet to run");
    let deploy = claim.job.expect("it does not wait on a server that is away");
    assert!(deploy.kind.is_deploy());
    world.calls_in("srv_build", "build", true);
    assert_eq!(world.asks("srv_build").job, None, "a prebuild whose deploy's job was taken is never built");
    let waiting = block_on(world.jobs.waiting(&[project().id], world.clock.now())).unwrap();
    assert!(waiting.is_empty(), "and it is closed: {waiting:?}");
}

#[test]
fn builds_where_its_app_runs_without_a_bucket_an_agent_that_builds_ahead_or_a_server_lacking_build() {
    let world = World { bucket: false, ..World::new() };
    world.deploy();
    assert!(
        world.asks("srv_app").job.is_some_and(|job| job.kind.is_deploy()),
        "no bucket to hand it over in"
    );
    let world = World::new();
    world.calls_in("srv_build", "build", false);
    world.deploy();
    assert!(world.asks("srv_app").job.is_some(), "an older agent is no build server");
    let world = World::new();
    world.calls_in("srv_app", "prod,preview,build", false);
    world.deploy();
    let asked = world.asks("srv_app");
    assert!(asked.job.is_some() && !asked.queued_ahead, "it builds its own");
}

/// The build may still be running there, its `release:` command with it.
#[test]
fn the_apps_server_waits_for_a_live_lease_whatever_became_of_its_holder() {
    for lost in ["its label", "the bucket"] {
        let mut world = World::new();
        world.deploy();
        world.asks("srv_app");
        world.asks("srv_build").job.expect("the build server holds the prebuild");
        match lost {
            "its label" => world.calls_in("srv_build", "prod", true),
            _ => world.bucket = false,
        }
        world.wait(29);
        assert_eq!(world.asks("srv_app").job, None, "without {lost}, its lease is still live");
        world.wait(1);
        let claim = world.asks("srv_app").job;
        assert!(claim.is_some_and(|job| job.kind.is_deploy()), "without {lost}, its lease ran out");
    }
}

#[test]
fn only_a_build_server_takes_a_prebuild() {
    let world = World::new();
    world.calls_in("srv_other", "preview", false);
    world.deploy();
    world.asks("srv_app");
    assert_eq!(world.asks("srv_other").job, None);
    let ahead = block_on(world.jobs.waiting(&[project().id], world.clock.now())).unwrap();
    assert!(ahead.iter().any(|job| job.kind.is_ahead() && job.lease.state == JobState::Queued));
}

#[test]
fn the_apps_server_never_builds_a_revision_whose_prebuild_failed_even_before_the_deployment_heard() {
    let world = World::new();
    let revision = world.deploy();
    world.asks("srv_app");
    let ahead = world.asks("srv_build").job.unwrap();
    // The queue has the prebuild's end; the deployment is not told yet (its report is on its way).
    let failed = Err("built on srv_build: no package.json".to_owned());
    block_on(world.jobs.finish(&ahead.id, &server("srv_build"), world.clock.now(), failed)).unwrap();
    assert_eq!(world.revision(&revision).status, RevisionStatus::Building);
    assert_eq!(world.asks("srv_app").job, None, "its job is closed, not built");
    let found = world.revision(&revision);
    assert_eq!(found.status, RevisionStatus::Failed);
    assert_eq!(found.failure.as_deref(), Some("built on srv_build: no package.json"));
}

#[path = "prebuilds_kinds_tests.rs"]
mod kinds;
#[path = "prebuilds_removed_tests.rs"]
mod removed;
#[path = "sealing_tests.rs"]
mod sealing;
