use weft_adapter_fakes::{ManualClock, MemoryDeployments, MemoryJobs, MemoryServers, SequentialIds};
use weft_domain::{AgentReport, ProjectId, ProjectSlug, RepoRef, RevisionStatus, TeamId, Timestamp};
use weft_ports::{DeploymentStore, ServerStore};
use weft_testkit::block_on;

use super::*;

struct World {
    jobs: MemoryJobs,
    deployments: MemoryDeployments,
    servers: MemoryServers,
    ids: SequentialIds,
    clock: ManualClock,
}

const POLICY: BuildPolicy = BuildPolicy { lease: Duration::from_secs(30), max_attempts: 2, max_renewals: 10 };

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

    fn builds(&self) -> Builds<'_, MemoryJobs, MemoryDeployments, MemoryServers, SequentialIds, ManualClock> {
        Builds {
            jobs: &self.jobs,
            deployments: &self.deployments,
            servers: &self.servers,
            ids: &self.ids,
            clock: &self.clock,
            policy: POLICY,
        }
    }

    fn status(&self, revision: &RevisionId) -> RevisionStatus {
        block_on(self.deployments.revision(&project().id, revision)).unwrap().unwrap().status
    }

    fn production(&self) -> Option<RevisionId> {
        block_on(self.deployments.alias(&project().id)).unwrap().current().cloned()
    }

    fn wait(&self, seconds: u64) {
        self.clock.advance(Duration::from_secs(seconds));
    }
}

/// Commits as GitHub sends them: full ids.
const PUSHED: &str = "abc1230000000000000000000000000000000000";
const NEXT: &str = "def4560000000000000000000000000000000000";

fn project() -> Project {
    Project {
        id: ProjectId::parse("prj_1").unwrap(),
        team: TeamId::first(),
        name: ProjectSlug::parse("shop").unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        root: None,
        access: weft_domain::AccessPolicy::default(),
        freeze: weft_domain::FreezePolicy::default(),
        firewall: weft_domain::Firewall::default(),
        production_branch: "main".to_owned(),
        build: Default::default(),
        created_at: Timestamp::from_millis(0),
    }
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

#[test]
fn turns_a_deploy_into_a_building_revision_and_a_build_job() {
    let world = World::new();
    let (revision, job) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    assert_eq!(revision.status, RevisionStatus::Building);
    assert_eq!(job.kind.idempotency_key(), format!("build:{}", revision.id));
    assert_eq!(job.lease.state, JobState::Queued);
}

#[test]
fn queues_a_build_as_production_or_a_preview_as_its_project_names_its_production_branch() {
    let world = World::new();
    let master = Project { production_branch: "master".to_owned(), ..project() };
    let (_, production) = block_on(world.builds().deploy(&master, "master", None)).unwrap();
    let (_, preview) = block_on(world.builds().deploy(&master, "main", None)).unwrap();
    assert_eq!(app_of(&production), (master.id.clone(), EnvTarget::Production));
    assert_eq!(app_of(&preview), (master.id.clone(), EnvTarget::Preview));
    let plan = block_on(world.builds().plan(&master, "master", None)).unwrap();
    assert_eq!(plan.environment, EnvTarget::Production);
}

#[test]
fn puts_a_build_live_when_the_server_holding_it_reports_success() {
    let world = World::new();
    let (revision, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let job = block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().unwrap();
    world.wait(20);
    block_on(world.builds().renew(&job.id, &server("s1"))).unwrap();
    world.wait(20);
    block_on(world.builds().report(&job.id, &server("s1"), BuildEnd::Ready, Vec::new(), None)).unwrap();
    assert_eq!((world.status(&revision.id), world.production()), (RevisionStatus::Ready, Some(revision.id)));
}

#[test]
fn never_hands_a_server_another_teams_build_nor_places_it_there() {
    let world = World::new();
    block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    assert_eq!(block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| false)).unwrap(), None);
    assert_eq!(block_on(world.servers.placements()).unwrap(), Vec::new(), "nothing was placed on s1");
    assert!(
        block_on(
            world.builds().claim(&server("s2"), &TeamId::first(), |job| job.kind.app().0 == &project().id)
        )
        .unwrap()
        .is_some()
    );
}

#[test]
fn keeps_the_commit_a_deploy_of_a_branch_was_built_from_and_never_one_git_would_read_as_an_option() {
    let world = World::new();
    let commit = |revision: &RevisionId| {
        block_on(world.deployments.revision(&project().id, revision)).unwrap().unwrap().commit
    };
    let (tip, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let job = block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().unwrap();
    let built = "4f2a9c0d1e3b5a7c9e1f3a5b7c9d1e3f5a7b9c0d".to_owned();
    block_on(world.builds().report(&job.id, &server("s1"), BuildEnd::Ready, Vec::new(), Some(built.clone())))
        .unwrap();
    assert_eq!(commit(&tip.id), Some(built), "the branch's tip, as the server found it");
    let (named, _) = block_on(world.builds().deploy(&project(), "main", Some("a".repeat(40)))).unwrap();
    let job = block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().unwrap();
    block_on(world.builds().report(
        &job.id,
        &server("s1"),
        BuildEnd::Ready,
        Vec::new(),
        Some("b".repeat(40)),
    ))
    .unwrap();
    assert_eq!(commit(&named.id), Some("a".repeat(40)), "the commit the deploy named stays");
    let (sly, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let job = block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().unwrap();
    block_on(world.builds().report(
        &job.id,
        &server("s1"),
        BuildEnd::Ready,
        Vec::new(),
        Some("--upload-pack=x".into()),
    ))
    .unwrap();
    assert_eq!(commit(&sly.id), None);
}

#[test]
fn gives_a_build_back_only_to_the_server_its_app_is_placed_on_when_that_server_went_quiet() {
    let world = World::new();
    let (revision, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let job = block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().unwrap();
    world.wait(31);
    // The app runs where it is built: another server does not take its build over.
    assert_eq!(block_on(world.builds().claim(&server("s2"), &TeamId::first(), |_| true)).unwrap(), None);
    let stale = block_on(world.builds().report(&job.id, &server("s1"), BuildEnd::Ready, Vec::new(), None));
    assert_eq!(
        stale,
        Err(BuildError::Queue(JobQueueError::Lease(LeaseError::NotHolder))),
        "its lease ran out"
    );
    let again = block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().unwrap();
    assert_eq!(again.id, job.id, "back on its feet, the same server builds it again");
    block_on(world.builds().report(
        &job.id,
        &server("s1"),
        BuildEnd::Failed("npm run build exited 1".into()),
        Vec::new(),
        None,
    ))
    .unwrap();
    assert_eq!(world.status(&revision.id), RevisionStatus::Failed);
}

#[test]
fn takes_a_retried_report_of_the_same_outcome_and_refuses_a_different_one() {
    let world = World::new();
    block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let job = block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().unwrap();
    block_on(world.builds().report(&job.id, &server("s1"), BuildEnd::Ready, Vec::new(), None)).unwrap();
    assert!(
        block_on(world.builds().report(&job.id, &server("s1"), BuildEnd::Ready, Vec::new(), None)).is_ok(),
        "a retry is safe"
    );
    let changed = block_on(world.builds().report(
        &job.id,
        &server("s1"),
        BuildEnd::Failed("late".into()),
        Vec::new(),
        None,
    ));
    assert_eq!(changed, Err(BuildError::Queue(JobQueueError::Lease(LeaseError::Finished))));
}

#[test]
fn fails_a_build_whose_server_stopped_responding_on_every_attempt() {
    let world = World::new();
    let (revision, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap();
    world.wait(31);
    block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap();
    world.wait(31);
    assert_eq!(block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap(), None);
    assert_eq!(world.status(&revision.id), RevisionStatus::Failed);
    assert_eq!(world.production(), None);
}

#[test]
fn deploys_a_pushed_commit_once_however_often_it_is_delivered() {
    let world = World::new();
    let first = block_on(world.builds().deploy_push(&project(), "feature/x", PUSHED)).unwrap();
    let (revision, job) = first.expect("the first delivery deploys");
    assert_eq!(revision.commit.as_deref(), Some(PUSHED));
    let JobKind::Build { commit, .. } = &job.kind else { panic!("a build") };
    assert_eq!(commit.as_deref(), Some(PUSHED));
    assert!(block_on(world.builds().deploy_push(&project(), "feature/x", PUSHED)).unwrap().is_none());
    // The same commit on another branch, or the next commit, is a deploy of its own.
    assert!(block_on(world.builds().deploy_push(&project(), "main", PUSHED)).unwrap().is_some());
    assert!(block_on(world.builds().deploy_push(&project(), "feature/x", NEXT)).unwrap().is_some());
}

#[test]
fn deploys_a_pushed_commit_again_after_it_failed() {
    let world = World::new();
    let (_, job) = block_on(world.builds().deploy_push(&project(), "main", PUSHED)).unwrap().unwrap();
    let claimed = block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().unwrap();
    assert_eq!(claimed.id, job.id);
    block_on(world.builds().report(
        &job.id,
        &server("s1"),
        BuildEnd::Failed("flaky".into()),
        Vec::new(),
        None,
    ))
    .unwrap();
    assert!(block_on(world.builds().deploy_push(&project(), "main", PUSHED)).unwrap().is_some());
}

#[test]
fn refuses_a_branch_or_commit_git_could_take_for_an_option_and_queues_nothing() {
    let world = World::new();
    let attack = "--upload-pack=touch /tmp/x";
    let by_commit = block_on(world.builds().deploy(&project(), "main", Some(attack.to_owned())));
    assert!(matches!(by_commit, Err(BuildError::Deploy(DeployError::Ref(_)))), "{by_commit:?}");
    let by_branch = block_on(world.builds().deploy(&project(), attack, None));
    assert!(matches!(by_branch, Err(BuildError::Deploy(DeployError::Ref(_)))), "{by_branch:?}");
    let by_push = block_on(world.builds().deploy_push(&project(), "main", attack));
    assert!(by_push.is_err(), "{by_push:?}");
    assert!(block_on(world.deployments.revisions(&project().id)).unwrap().is_empty());
    assert!(block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().is_none());
}

#[test]
fn a_plan_says_where_a_deploy_would_go_and_queues_and_places_nothing() {
    let world = World::new();
    let nowhere = block_on(world.builds().plan(&project(), "feature/x", None)).unwrap();
    assert_eq!(nowhere.environment, EnvTarget::Preview);
    assert_eq!(nowhere.server, Err(NoPlacement::NoServers));
    block_on(world.servers.seen(
        &server("s1"),
        &TeamId::first(),
        &AgentReport::new("0.1.0", Some(2048)),
        world.clock.now(),
    ))
    .unwrap();
    let plan = block_on(world.builds().plan(&project(), "feature/x", None)).unwrap();
    assert_eq!((plan.server, plan.replaces), (Ok(server("s1")), None));
    assert!(block_on(world.servers.placements()).unwrap().is_empty(), "a plan places nothing");
    assert!(block_on(world.deployments.revisions(&project().id)).unwrap().is_empty());
    assert!(block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().is_none());
}

#[test]
fn a_plan_of_the_production_branch_says_what_it_would_replace() {
    let world = World::new();
    let (live, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let job = block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().unwrap();
    block_on(world.builds().report(&job.id, &server("s1"), BuildEnd::Ready, Vec::new(), None)).unwrap();
    let plan = block_on(world.builds().plan(&project(), "main", None)).unwrap();
    assert_eq!(plan.environment, EnvTarget::Production);
    assert_eq!(plan.replaces, Some(live.id));
    assert_eq!(plan.server, Ok(server("s1")), "production is placed on the server that built it");
}

#[test]
fn a_plan_is_refused_for_what_a_deploy_would_be_refused_for() {
    let world = World::new();
    let refused = block_on(world.builds().plan(&project(), "main", Some("abc1234")));
    assert!(matches!(refused, Err(BuildError::Deploy(DeployError::Ref(_)))), "{refused:?}");
}

/// A ready production deploy of the branch tip, built by `s1` from `commit`.
fn live_on_s1(world: &World, commit: &str) -> RevisionId {
    let (revision, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let job = block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().unwrap();
    block_on(world.builds().report(
        &job.id,
        &server("s1"),
        BuildEnd::Ready,
        Vec::new(),
        Some(commit.to_owned()),
    ))
    .unwrap();
    revision.id
}

#[test]
fn builds_a_live_revision_again_from_its_commit_for_the_server_that_lacks_it_alone() {
    let world = World::new();
    let commit = "c".repeat(40);
    let revision = live_on_s1(&world, &commit);
    let job =
        block_on(world.builds().rebuild(&project(), &revision, &server("s1"), "folder-2")).unwrap().unwrap();
    let JobKind::Build { commit: asked, again, .. } = &job.kind else { panic!("a build") };
    assert_eq!(asked.as_deref(), Some(commit.as_str()), "the same code, not the branch's tip today");
    assert_eq!(again.as_ref().map(|again| again.folder.as_str()), Some("folder-2"));
    let same =
        block_on(world.builds().rebuild(&project(), &revision, &server("s1"), "folder-2")).unwrap().unwrap();
    assert_eq!(same.id, job.id, "asked again from the same folder: the same job");
    assert_eq!(
        block_on(world.builds().claim(&server("s2"), &TeamId::first(), |_| true)).unwrap(),
        None,
        "it is s1's alone"
    );
    let taken = block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().unwrap();
    assert_eq!(taken.id, job.id);
    block_on(world.builds().report(
        &job.id,
        &server("s1"),
        BuildEnd::Failed("disk full".into()),
        Vec::new(),
        None,
    ))
    .unwrap();
    assert_eq!(
        (world.status(&revision), world.production()),
        (RevisionStatus::Ready, Some(revision)),
        "a rebuild changes nothing about the deployment, however it ends"
    );
}

#[test]
fn asks_for_a_rebuild_that_gave_up_again_in_the_next_round_and_never_two_at_once() {
    let world = World::new();
    let revision = live_on_s1(&world, &"c".repeat(40));
    let rebuild =
        || block_on(world.builds().rebuild(&project(), &revision, &server("s1"), "f2")).unwrap().unwrap();
    let first = rebuild();
    block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().unwrap();
    block_on(world.builds().report(
        &first.id,
        &server("s1"),
        BuildEnd::Failed("unreachable".into()),
        Vec::new(),
        None,
    ))
    .unwrap();
    let gave_up = rebuild();
    assert_eq!(gave_up.id, first.id, "given up, for the rest of the round it was asked in");
    assert!(matches!(gave_up.lease.state, JobState::Failed { .. }), "{:?}", gave_up.lease.state);
    world.wait(600);
    let again = rebuild();
    assert_ne!(again.id, first.id, "the next round asks again, so the app is not down there for good");
    assert_eq!(again.lease.state, JobState::Queued);
    world.wait(600);
    assert_eq!(rebuild().id, again.id, "still waiting a round later: never queued beside itself");
}

#[test]
fn rebuilds_only_a_ready_revision_of_an_app_placed_on_the_server_that_asks() {
    let world = World::new();
    let revision = live_on_s1(&world, &"c".repeat(40));
    let rebuild = |revision: &RevisionId, on: &str, folder: &str| {
        block_on(world.builds().rebuild(&project(), revision, &server(on), folder)).unwrap()
    };
    assert_eq!(rebuild(&revision, "s2", "f1"), None, "shop is placed on s1, not s2");
    assert_eq!(rebuild(&revision, "s1", "../../etc"), None, "a folder name that is not plain");
    let (building, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    assert_eq!(rebuild(&building.id, "s1", "f1"), None, "still building: its build is under way");
    assert_eq!(rebuild(&RevisionId::parse("rev_unknown").unwrap(), "s1", "f1"), None);
}

#[path = "builds_skip_tests.rs"]
mod skip;

#[path = "builds_move_tests.rs"]
mod moves;
