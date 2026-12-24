//! The removals that wait for branches deleted on GitHub (decision 0258; `specs/tla/PreviewRemoval.tla`), kept with the
//! deployments they are of: each step below is one transaction beside every other of the same project.

use std::collections::BTreeMap;
use std::future::Future;

use weft_domain::{ProjectId, Removed, Revision, RevisionId, Timestamp, WaitingRemoval};

use crate::DeploymentStoreError;

/// A branch has at most one removal that waits, which names the newest deployment it takes and when it is due.
///
/// - `branch_deleted` writes one down (`Deletion`), of the branch's newest deployment there is, for `due`. One that waits
///   already stays as it is, and a branch with no deployment left to remove gets none. Production's builds of a promoted
///   preview are not the branch's.
/// - `branch_pushed` calls it off (`Push`, `QuietPush`): nothing waits for the branch any more.
/// - `waiting_removals` gives those of a project by their branches, due or not.
/// - `add_pushed` is `DeploymentStore::add_revision` for a push (`PushAdds`), which calls off what began to wait since the
///   push arrived in the same step.
/// - `add_unless_waiting` is the same for a preview nobody asked for (`DeployAgain`): while a removal waits for its branch
///   it adds nothing, and says false.
/// - `due_removals` names the project and the branch of each that is due at `now`, the longest due first.
/// - `remove_due` takes the branch's if it still waits and is due at `removed.at`, and removes the deployments up to the
///   one it names as `DeploymentStore::remove_branch` does (`PassRemoves`), saying which: none when it was called off or
///   taken before. Whoever calls it has looked that the branch is not its project's production branch.
pub trait DeletedBranches: Send + Sync {
    fn branch_deleted(
        &self,
        project: &ProjectId,
        branch: &str,
        due: Timestamp,
    ) -> impl Future<Output = Result<(), DeploymentStoreError>> + Send;

    fn branch_pushed(
        &self,
        project: &ProjectId,
        branch: &str,
    ) -> impl Future<Output = Result<(), DeploymentStoreError>> + Send;

    fn waiting_removals(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<BTreeMap<String, WaitingRemoval>, DeploymentStoreError>> + Send;

    fn add_pushed(&self, revision: Revision)
    -> impl Future<Output = Result<(), DeploymentStoreError>> + Send;

    fn add_unless_waiting(
        &self,
        revision: Revision,
    ) -> impl Future<Output = Result<bool, DeploymentStoreError>> + Send;

    fn due_removals(
        &self,
        now: Timestamp,
    ) -> impl Future<Output = Result<Vec<(ProjectId, String)>, DeploymentStoreError>> + Send;

    fn remove_due(
        &self,
        project: &ProjectId,
        branch: &str,
        removed: Removed,
    ) -> impl Future<Output = Result<Vec<RevisionId>, DeploymentStoreError>> + Send;
}
