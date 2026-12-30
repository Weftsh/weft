use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryDeployments, MemoryJobs, MemoryServers, SequentialIds};
use weft_domain::{BuildEnd, ProjectSlug, RepoRef, TeamId};
use weft_ports::DeploymentStore;
use weft_testkit::block_on;

use super::*;
use crate::builds::Builds;

struct World {
    jobs: MemoryJobs,
    deployments: MemoryDeployments,
    servers: MemoryServers,
    ids: SequentialIds,
    clock: ManualClock,
}

const POLICY: BuildPolicy = BuildPolicy { lease: Duration::from_secs(30), max_attempts: 3, max_renewals: 10 };

impl World {
    fn new() -> Self {
        Self {
            jobs: MemoryJobs::default(),
            deployments: MemoryDeployments::default(),
            servers: MemoryServers::default(),
            ids: SequentialIds::default(),
            clock: ManualClock::at(0),
        }
    }

    fn builds(
        &self,
    ) -> Builds<'_, MemoryJobs, MemoryDeployments, MemoryServers, SequentialIds, ManualClock, Unbilled> {
        let (jobs, deployments, servers, ids, clock) =
            (&self.jobs, &self.deployments, &self.servers, &self.ids, &self.clock);
        Builds { jobs, deployments, servers, ids, clock, policy: POLICY, gate: Unbilled }
    }

    fn runs(&self) -> Runs<'_, MemoryJobs, MemoryDeployments, MemoryServers, SequentialIds, ManualClock> {
        let (jobs, deployments, servers, ids, clock) =
            (&self.jobs, &self.deployments, &self.servers, &self.ids, &self.clock);
        Runs { jobs, deployments, servers, ids, clock, policy: POLICY }
    }

    /// A ready deployment of `branch`, built and placed on `on`.
    fn deployed(&self, branch: &str, on: &str) -> RevisionId {
        let (revision, _) = block_on(self.builds().deploy(&project(), branch, None)).unwrap();
        let job = self.claim(on, true).unwrap();
        block_on(self.builds().report(&job.id, &server(on), BuildEnd::Ready, Vec::new(), None, None))
            .unwrap();
        revision.id
    }

    /// What `on` is handed when it asks for work, as an agent that takes runs or one from before them.
    fn claim(&self, on: &str, takes_runs: bool) -> Option<Job> {
        let builds = self.builds();
        block_on(builds.claim_for(&server(on), &TeamId::first(), false, &[project()], takes_runs))
            .unwrap()
            .job
    }

    fn read(&self, run: &Run) -> Run {
        block_on(self.runs().get(&project().id, &run.id)).unwrap().0
    }

    fn wait(&self, seconds: u64) {
        self.clock.advance(Duration::from_secs(seconds));
    }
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

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn command(text: &str) -> RunCommand {
    RunCommand::parse(text).unwrap()
}

#[test]
fn runs_a_command_against_production_on_the_server_its_app_runs_on_alone() {
    let world = World::new();
    let production = world.deployed("main", "s1");
    let run = block_on(world.runs().start(&project(), None, command("node migrate.js"))).unwrap();
    assert_eq!((&run.revision, &run.server, &run.state), (&production, &server("s1"), &RunState::Queued));
    assert_eq!(world.claim("s2", true), None, "s2 does not run the app");
    let job = world.claim("s1", true).unwrap();
    assert_eq!(job.id, run.id);
    assert_eq!(world.read(&run).state, RunState::Running);
    let ended = block_on(world.runs().report(&job.id, &server("s1"), &RunEnd::Exited(0))).unwrap();
    assert_eq!(ended.state, RunState::Ended(RunEnd::Exited(0)));
}

#[test]
fn keeps_the_exit_code_of_a_command_that_failed_and_leaves_the_deployment_as_it_was() {
    let world = World::new();
    let production = world.deployed("main", "s1");
    let run = block_on(world.runs().start(&project(), Some(&production), command("exit 3"))).unwrap();
    world.claim("s1", true).unwrap();
    block_on(world.runs().report(&run.id, &server("s1"), &RunEnd::Exited(3))).unwrap();
    let got = world.read(&run);
    assert_eq!(got.state, RunState::Ended(RunEnd::Exited(3)));
    let revision = block_on(world.deployments.revision(&project().id, &production)).unwrap().unwrap();
    assert_eq!(revision.status, RevisionStatus::Ready);
    assert_eq!(block_on(world.deployments.alias(&project().id)).unwrap().current(), Some(&production));
}

#[test]
fn tries_a_run_once_and_fails_it_when_its_server_goes_quiet() {
    let world = World::new();
    world.deployed("main", "s1");
    let run = block_on(world.runs().start(&project(), None, command("node migrate.js"))).unwrap();
    world.claim("s1", true).unwrap();
    world.wait(31);
    assert_eq!(world.claim("s1", true), None, "not handed out again, even to its own server");
    let got = world.read(&run);
    assert!(matches!(got.state, RunState::Ended(RunEnd::Stopped(_))), "{got:?}");
    assert_eq!(
        block_on(world.runs().report(&run.id, &server("s1"), &RunEnd::Exited(0))),
        Err(RunError::Queue(JobQueueError::Lease(LeaseError::Finished))),
        "the quiet server cannot say otherwise once it is back"
    );
}

#[test]
fn fails_a_quiet_run_as_it_is_read_once_its_lease_has_run_out_though_no_server_asked_for_work() {
    let world = World::new();
    world.deployed("main", "s1");
    let run = block_on(world.runs().start(&project(), None, command("node migrate.js"))).unwrap();
    world.claim("s1", true).unwrap();
    world.wait(29);
    assert_eq!(world.read(&run).state, RunState::Running);
    world.wait(2);
    let got = world.read(&run);
    let quiet = RunEnd::Stopped("the server stopped responding on every attempt".to_owned());
    assert_eq!(got.state, RunState::Ended(quiet));
}

/// The deployment failed with nobody told: its team's webhook for a deploy that failed was sent nothing.
#[test]
fn answers_the_deployments_that_failed_as_a_quiet_run_was_read() {
    let world = World::new();
    world.deployed("main", "s1");
    let (building, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    for _ in 1..POLICY.max_attempts {
        world.claim("s1", false).unwrap();
        world.wait(31);
    }
    world.claim("s1", false).unwrap();
    let run = block_on(world.runs().start(&project(), None, command("node migrate.js"))).unwrap();
    world.claim("s1", true).unwrap();
    world.wait(31);
    // The build's last lease and the run's have both run out, and no server asks for work.
    let (_, ended) = block_on(world.runs().get(&project().id, &run.id)).unwrap();
    let ended: Vec<_> = ended.0.iter().map(|revision| (&revision.id, revision.status)).collect();
    assert_eq!(ended, [(&building.id, RevisionStatus::Failed)]);
}

#[test]
fn never_hands_a_run_to_an_agent_from_before_runs() {
    let world = World::new();
    world.deployed("main", "s1");
    block_on(world.runs().start(&project(), None, command("node migrate.js"))).unwrap();
    assert_eq!(world.claim("s1", false), None);
    assert!(world.claim("s1", true).is_some());
}

#[test]
fn runs_a_command_against_a_preview_named_on_its_server() {
    let world = World::new();
    world.deployed("main", "s1");
    let preview = world.deployed("fix/login", "s1");
    let run = block_on(world.runs().start(&project(), Some(&preview), command("npm test"))).unwrap();
    assert_eq!((run.revision, run.environment), (preview, EnvTarget::Preview));
}

#[test]
fn runs_a_command_against_a_promoted_preview_on_the_server_that_built_it() {
    let world = World::new();
    world.deployed("main", "s1");
    let preview = world.deployed("feature", "s2");
    // Pointed at itself, as promoting it did before decision 0248.
    let mut alias = block_on(world.deployments.alias(&project().id)).unwrap();
    let read = alias.version();
    alias.promote(&preview, weft_domain::RevisionStatus::Ready, read).unwrap();
    block_on(world.deployments.save_alias(&project().id, &alias, read)).unwrap();
    let run = block_on(world.runs().start(&project(), None, command("ls"))).unwrap();
    assert_eq!((run.revision, run.server), (preview, server("s2")), "s1 may not have its build yet");
}

#[test]
fn refuses_a_run_with_nothing_in_production_or_against_a_deployment_not_ready() {
    let world = World::new();
    assert_eq!(
        block_on(world.runs().start(&project(), None, command("ls"))),
        Err(RunError::NoProduction { project: "shop".to_owned() })
    );
    let (building, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let refused = block_on(world.runs().start(&project(), Some(&building.id), command("ls")));
    assert_eq!(refused, Err(RunError::NotReady { revision: building.id, status: "still building" }));
    let unknown = RevisionId::parse("rev_nope").unwrap();
    let refused = block_on(world.runs().start(&project(), Some(&unknown), command("ls")));
    assert_eq!(refused, Err(RunError::Deploy(DeployError::UnknownRevision(unknown))));
}

#[test]
fn answers_a_repeated_report_with_the_run_and_refuses_one_that_says_otherwise() {
    let world = World::new();
    world.deployed("main", "s1");
    let run = block_on(world.runs().start(&project(), None, command("exit 2"))).unwrap();
    world.claim("s1", true).unwrap();
    block_on(world.runs().report(&run.id, &server("s1"), &RunEnd::Exited(2))).unwrap();
    let again = block_on(world.runs().report(&run.id, &server("s1"), &RunEnd::Exited(2))).unwrap();
    assert_eq!(again.state, RunState::Ended(RunEnd::Exited(2)));
    assert!(block_on(world.runs().report(&run.id, &server("s1"), &RunEnd::Exited(0))).is_err());
}

#[test]
fn finds_no_run_of_another_project_nor_a_build_by_its_id() {
    let world = World::new();
    world.deployed("main", "s1");
    let run = block_on(world.runs().start(&project(), None, command("ls"))).unwrap();
    let other = ProjectId::parse("prj_2").unwrap();
    assert_eq!(block_on(world.runs().get(&other, &run.id)), Err(RunError::Unknown(run.id.clone())));
    let (_, build) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    assert_eq!(block_on(world.runs().get(&project().id, &build.id)), Err(RunError::Unknown(build.id)));
}
