use weft_adapter_fakes::{ManualClock, MemoryDeployments, SequentialIds};
use weft_domain::{EnvTarget, ProductionAlias, RepoRef, Running, TeamId, Timestamp};
use weft_testkit::block_on;

use super::*;

struct World {
    store: MemoryDeployments,
    ids: SequentialIds,
    clock: ManualClock,
}

impl World {
    fn new() -> Self {
        Self { store: MemoryDeployments::default(), ids: SequentialIds::default(), clock: ManualClock::at(5) }
    }

    fn deployments(&self) -> Deployments<'_, MemoryDeployments, SequentialIds, ManualClock> {
        Deployments { store: &self.store, ids: &self.ids, clock: &self.clock }
    }

    /// A finished build of `branch`, ready or failed.
    fn built(&self, branch: &str, ok: bool) -> RevisionId {
        let revision = block_on(self.deployments().start(&project(), branch, None)).unwrap();
        let outcome = if ok { BuildEnd::Ready } else { BuildEnd::Failed("the build failed".to_owned()) };
        block_on(self.deployments().finish(&project().id, &revision.id, outcome, Vec::new(), None, None))
            .unwrap();
        revision.id
    }

    fn production(&self) -> Option<RevisionId> {
        block_on(self.deployments().list(&project().id)).unwrap().production
    }
}

fn project() -> Project {
    Project {
        id: ProjectId::parse("prj_1").unwrap(),
        team: TeamId::first(),
        name: weft_domain::ProjectSlug::parse("shop").unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        root: None,
        access: weft_domain::AccessPolicy::default(),
        freeze: weft_domain::FreezePolicy::default(),
        memory: weft_domain::MemoryFigures::default(),
        firewall: weft_domain::Firewall::default(),
        production_branch: "main".to_owned(),
        branch_previews_enabled: true,
        auto_deploy: true,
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

#[test]
fn starts_a_deploy_as_a_building_revision() {
    let world = World::new();
    let revision =
        block_on(world.deployments().start(&project(), "main", Some("abc".repeat(13) + "d"))).unwrap();
    assert_eq!(
        (revision.id.as_str(), revision.status, revision.created_at.as_millis()),
        ("rev_1", RevisionStatus::Building, 5)
    );
    assert_eq!(world.production(), None, "nothing goes live before its build finishes");
}

#[test]
fn puts_a_ready_build_of_the_production_branch_live() {
    let world = World::new();
    let first = world.built("main", true);
    assert_eq!(world.production(), Some(first));
}

#[test]
fn a_deploy_of_the_projects_own_production_branch_goes_live_whatever_it_is_called() {
    let world = World::new();
    let master = Project { production_branch: "master".to_owned(), ..project() };
    let main = block_on(world.deployments().start(&master, "main", None)).unwrap();
    let live = block_on(world.deployments().start(&master, "master", None)).unwrap();
    assert_eq!((main.environment, live.environment), (EnvTarget::Preview, EnvTarget::Production));
    for revision in [&main, &live] {
        block_on(world.deployments().finish(
            &master.id,
            &revision.id,
            BuildEnd::Ready,
            Vec::new(),
            None,
            None,
        ))
        .unwrap();
    }
    assert_eq!(world.production(), Some(live.id));
}

#[test]
fn a_build_goes_live_or_not_as_it_was_deployed_whatever_the_branch_is_by_the_time_it_finishes() {
    let world = World::new();
    let before = project();
    let preview = block_on(world.deployments().start(&before, "release", None)).unwrap();
    let production = block_on(world.deployments().start(&before, "main", None)).unwrap();
    // The project's production branch becomes `release` while both build.
    let after = Project { production_branch: "release".to_owned(), ..project() };
    block_on(world.deployments().finish(&after.id, &preview.id, BuildEnd::Ready, Vec::new(), None, None))
        .unwrap();
    assert_eq!(world.production(), None, "a preview's build, with a preview's variables, never goes live");
    block_on(world.deployments().finish(&after.id, &production.id, BuildEnd::Ready, Vec::new(), None, None))
        .unwrap();
    assert_eq!(world.production(), Some(production.id), "deployed as production's, so it goes live");
    let next = block_on(world.deployments().start(&after, "release", None)).unwrap();
    block_on(world.deployments().finish(&after.id, &next.id, BuildEnd::Ready, Vec::new(), None, None))
        .unwrap();
    assert_eq!(world.production(), Some(next.id), "the new branch's next deploy goes live");
}

#[test]
fn leaves_production_alone_for_previews_and_failed_builds() {
    let world = World::new();
    let live = world.built("main", true);
    world.built("feature/x", true);
    world.built("main", false);
    assert_eq!(world.production(), Some(live));
}

#[test]
fn rolls_back_without_rebuilding_and_promotes_any_ready_revision() {
    let world = World::new();
    let first = world.built("main", true);
    let second = world.built("main", true);
    assert_eq!(block_on(world.deployments().rollback(&project().id)).unwrap().id, first);
    assert_eq!(world.production(), Some(first));
    assert_eq!(block_on(world.deployments().promote(&project().id, &second)).unwrap().id, second);
    assert_eq!(world.production(), Some(second));
}

#[test]
fn refuses_to_promote_a_failed_or_unknown_revision() {
    let world = World::new();
    let failed = world.built("main", false);
    assert_eq!(
        block_on(world.deployments().promote(&project().id, &failed)),
        Err(DeployError::Alias(AliasError::NotReady(failed)))
    );
    let unknown = RevisionId::parse("rev_404").unwrap();
    assert_eq!(
        block_on(world.deployments().promote(&project().id, &unknown)),
        Err(DeployError::UnknownRevision(unknown))
    );
}

#[test]
fn finishes_a_build_only_once() {
    let world = World::new();
    let id = world.built("main", true);
    let again = block_on(world.deployments().finish(
        &project().id,
        &id,
        BuildEnd::Failed("late".into()),
        Vec::new(),
        None,
        None,
    ));
    assert!(matches!(again, Err(DeployError::Status(_))), "{again:?}");
}

#[test]
fn takes_a_repeated_report_without_moving_production_back() {
    let world = World::new();
    let older = world.built("main", true);
    let newer = world.built("main", true);
    let repeated =
        block_on(world.deployments().finish(&project().id, &older, BuildEnd::Ready, Vec::new(), None, None))
            .unwrap();
    assert_eq!(repeated.status, RevisionStatus::Ready);
    assert_eq!(world.production(), Some(newer), "a late, repeated report never rolls production back");
}

#[test]
fn says_when_there_is_nothing_to_roll_back_to() {
    let world = World::new();
    world.built("main", true);
    assert_eq!(
        block_on(world.deployments().rollback(&project().id)),
        Err(DeployError::Alias(AliasError::NothingToRollBackTo))
    );
}

/// A store whose alias always changes between the read and the write.
#[derive(Debug, Default)]
struct AlwaysRacing(MemoryDeployments);

impl DeploymentStore for AlwaysRacing {
    async fn add_revision(&self, revision: Revision) -> Result<(), DeploymentStoreError> {
        self.0.add_revision(revision).await
    }
    async fn set_status(
        &self,
        p: &ProjectId,
        r: &RevisionId,
        s: RevisionStatus,
        f: Option<String>,
        w: Vec<String>,
        c: Option<String>,
        commit_message: Option<String>,
    ) -> Result<(), DeploymentStoreError> {
        self.0.set_status(p, r, s, f, w, c, commit_message).await
    }
    async fn set_running(
        &self,
        p: &ProjectId,
        r: &RevisionId,
        running: Running,
    ) -> Result<(), DeploymentStoreError> {
        self.0.set_running(p, r, running).await
    }
    async fn set_smoke(
        &self,
        p: &ProjectId,
        r: &RevisionId,
        smoke: weft_domain::SmokeTest,
    ) -> Result<(), DeploymentStoreError> {
        self.0.set_smoke(p, r, smoke).await
    }
    async fn revision(
        &self,
        p: &ProjectId,
        r: &RevisionId,
    ) -> Result<Option<Revision>, DeploymentStoreError> {
        self.0.revision(p, r).await
    }
    async fn revisions(&self, p: &ProjectId) -> Result<Vec<Revision>, DeploymentStoreError> {
        self.0.revisions(p).await
    }
    async fn building(
        &self,
        p: &[ProjectId],
        named: &std::collections::BTreeSet<RevisionId>,
    ) -> Result<std::collections::BTreeSet<RevisionId>, DeploymentStoreError> {
        self.0.building(p, named).await
    }
    async fn removed(
        &self,
        p: &[ProjectId],
        named: &std::collections::BTreeSet<RevisionId>,
    ) -> Result<std::collections::BTreeSet<RevisionId>, DeploymentStoreError> {
        self.0.removed(p, named).await
    }
    async fn alias(&self, p: &ProjectId) -> Result<ProductionAlias, DeploymentStoreError> {
        self.0.alias(p).await
    }
    async fn save_alias(
        &self,
        _: &ProjectId,
        _: &ProductionAlias,
        _: u64,
    ) -> Result<(), DeploymentStoreError> {
        Err(DeploymentStoreError::Conflict)
    }
    async fn remove_branch(
        &self,
        p: &ProjectId,
        branch: &str,
        newest: Option<&RevisionId>,
        removed: weft_domain::Removed,
    ) -> Result<Vec<RevisionId>, DeploymentStoreError> {
        self.0.remove_branch(p, branch, newest, removed).await
    }
}

#[test]
fn gives_up_with_a_clear_answer_when_production_keeps_changing() {
    let store = AlwaysRacing::default();
    let (ids, clock) = (SequentialIds::default(), ManualClock::at(0));
    let deployments = Deployments { store: &store, ids: &ids, clock: &clock };
    let revision = block_on(deployments.start(&project(), "main", None)).unwrap();
    let shop = project().id;
    let built = deployments.finish(&shop, &revision.id, BuildEnd::Ready, Vec::new(), None, None);
    assert_eq!(block_on(built), Err(DeployError::Busy), "kept ready, and not live");
    assert_eq!(block_on(deployments.promote(&project().id, &revision.id)), Err(DeployError::Busy));
}

impl World {
    fn started(&self) -> RevisionId {
        block_on(self.deployments().start(&project(), "main", None)).unwrap().id
    }

    fn finished(&self, revision: &RevisionId) {
        block_on(self.deployments().finish(&project().id, revision, BuildEnd::Ready, Vec::new(), None, None))
            .unwrap();
    }
}

#[test]
fn keeps_the_newer_deploy_live_when_an_earlier_ones_build_finishes_last() {
    let world = World::new();
    let (earlier, later) = (world.started(), world.started());
    world.finished(&later);
    world.finished(&earlier);
    assert_eq!(
        world.production(),
        Some(later),
        "a slow build of an earlier push never takes production back"
    );
    let list = block_on(world.deployments().list(&project().id)).unwrap();
    let status = list.revisions.iter().find(|r| r.id == earlier).map(|r| r.status);
    assert_eq!(status, Some(RevisionStatus::Ready), "it stays a deployment a person may promote");
}

#[test]
fn holds_a_rollback_while_builds_finish_until_a_person_promotes_one() {
    let world = World::new();
    let first = world.built("main", true);
    world.built("main", true);
    let running = world.started();
    block_on(world.deployments().rollback(&project().id)).unwrap();
    world.finished(&running);
    let list = block_on(world.deployments().list(&project().id)).unwrap();
    assert_eq!((list.production, list.rolled_back), (Some(first), true), "the rollback holds");
    block_on(world.deployments().promote(&project().id, &running)).unwrap();
    let next = world.built("main", true);
    let list = block_on(world.deployments().list(&project().id)).unwrap();
    assert_eq!(
        (list.production, list.rolled_back),
        (Some(next), false),
        "promoting by hand lets builds go live"
    );
}

fn a_web_process() -> Running {
    let site = weft_domain::Site::Server { command: "npm start".to_owned(), framework: None };
    let (functions, workers, crons) = (Vec::new(), Vec::new(), Vec::new());
    Running { site, toolchain: None, functions, workers, crons, no_site: false }
}

#[test]
fn keeps_what_a_ready_build_runs_held_to_what_a_deployment_keeps() {
    let world = World::new();
    let ready = world.built("main", true);
    let many = Running { functions: vec!["fn".to_owned(); 500], ..a_web_process() };
    let of = block_on(world.deployments().find(&project().id, &ready)).unwrap();
    block_on(world.deployments().describe(&of, many)).unwrap();
    let kept = block_on(world.store.revision(&project().id, &ready)).unwrap().unwrap().running.unwrap();
    assert_eq!((kept.site, kept.functions.len()), (a_web_process().site, weft_domain::RUNNING_LIST_LIMIT));
}

#[test]
fn keeps_nothing_of_what_a_failed_build_would_have_run() {
    let world = World::new();
    let failed = world.built("main", false);
    let of = block_on(world.deployments().find(&project().id, &failed)).unwrap();
    block_on(world.deployments().describe(&of, a_web_process())).unwrap();
    assert_eq!(block_on(world.store.revision(&project().id, &failed)).unwrap().unwrap().running, None);
}

#[test]
fn keeps_how_a_ready_previews_smoke_test_went_and_no_one_elses() {
    let world = World::new();
    let preview = world.built("feature", true);
    let test = weft_domain::SmokeTest {
        status: None,
        millis: 30_000,
        note: Some(format!("nothing answered\n{}", "x".repeat(500))),
        screenshot: None,
    };
    let kept = block_on(world.deployments().record_smoke(&project().id, &preview, test.clone())).unwrap();
    let note = kept.smoke.and_then(|smoke| smoke.note).unwrap();
    assert!(note.starts_with("nothing answered x"), "{note}");
    assert_eq!(note.chars().count(), weft_domain::LONGEST_SMOKE_NOTE);

    // Production is checked by its uptime checks, a failed build serves nothing, and another project's is not ours.
    let production = world.built("main", true);
    let failed = world.built("broken", false);
    for refused in [production, failed] {
        assert_eq!(
            block_on(world.deployments().record_smoke(&project().id, &refused, test.clone())),
            Err(DeployError::NotSmokeTested(refused.clone()))
        );
        let kept = block_on(world.deployments().get(&project().id, &refused)).unwrap().unwrap();
        assert_eq!(kept.smoke, None);
    }
    let elsewhere = ProjectId::parse("prj_2").unwrap();
    assert_eq!(
        block_on(world.deployments().record_smoke(&elsewhere, &preview, test)),
        Err(DeployError::UnknownRevision(preview))
    );
}

#[path = "deployments_removed_tests.rs"]
mod removed;

#[path = "previews_removing_tests.rs"]
mod previews_removing;
