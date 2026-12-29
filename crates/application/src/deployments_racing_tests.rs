//! Production that keeps changing as a build goes live or a person promotes one.

use weft_domain::PassedByStop;

use super::*;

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
    async fn make_ready(&self, b: &Revision) -> Result<Result<(), PassedByStop>, DeploymentStoreError> {
        self.0.make_ready(b).await
    }
    async fn put_live(
        &self,
        _: &Revision,
        _: &ProductionAlias,
        _: u64,
    ) -> Result<Result<(), PassedByStop>, DeploymentStoreError> {
        Err(DeploymentStoreError::Conflict)
    }
    async fn pass_over(&self, _: &Revision, _: &ProductionAlias, _: u64) -> Result<(), DeploymentStoreError> {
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
