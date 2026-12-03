use weft_adapter_fakes::{ManualClock, MemoryDeployments, SequentialIds};
use weft_domain::{ProductionAlias, RepoRef, TeamId, Timestamp};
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
        let outcome = if ok { Ok(()) } else { Err("the build failed".to_owned()) };
        block_on(self.deployments().finish(&project().id, &revision.id, outcome, Vec::new(), "main", None))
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
        firewall: weft_domain::Firewall::default(),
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
    assert_eq!(block_on(world.deployments().rollback(&project().id)), Ok(first.clone()));
    assert_eq!(world.production(), Some(first));
    assert_eq!(block_on(world.deployments().promote(&project().id, &second)), Ok(()));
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
        Err("late".into()),
        Vec::new(),
        "main",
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
        block_on(world.deployments().finish(&project().id, &older, Ok(()), Vec::new(), "main", None))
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
    ) -> Result<(), DeploymentStoreError> {
        self.0.set_status(p, r, s, f, w, c).await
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
}

#[test]
fn gives_up_with_a_clear_answer_when_production_keeps_changing() {
    let store = AlwaysRacing::default();
    let (ids, clock) = (SequentialIds::default(), ManualClock::at(0));
    let deployments = Deployments { store: &store, ids: &ids, clock: &clock };
    let revision = block_on(deployments.start(&project(), "feature", None)).unwrap();
    block_on(deployments.finish(&project().id, &revision.id, Ok(()), Vec::new(), "main", None)).unwrap();
    assert_eq!(block_on(deployments.promote(&project().id, &revision.id)), Err(DeployError::Busy));
}

impl World {
    fn started(&self) -> RevisionId {
        block_on(self.deployments().start(&project(), "main", None)).unwrap().id
    }

    fn finished(&self, revision: &RevisionId) {
        block_on(self.deployments().finish(&project().id, revision, Ok(()), Vec::new(), "main", None))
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
