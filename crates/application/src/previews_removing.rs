//! Removing a branch's preview at once, as a person or an agent asks (decision 0258; `PersonAsks` and `PersonRemoves` of
//! `specs/tla/PreviewRemoval.tla`).

use weft_domain::{Project, Removed, RevisionId};
use weft_ports::{Clock, DeploymentStore, Ids};

use crate::deployments::{DeployError, Deployments, check};

/// What removing a preview did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewRemoval {
    /// The deployments it removed, newest first; none when all of the branch's were removed already.
    pub removed: Vec<RevisionId>,
    /// Those of them production serves or can be rolled back to, which stay for it.
    pub kept: Vec<RevisionId>,
}

impl<S: DeploymentStore, I: Ids + ?Sized, C: Clock + ?Sized> Deployments<'_, S, I, C> {
    /// Removes `branch`'s deployments up to the newest there is as this reads them, so one made meanwhile stays
    /// (`TakesOnlyWhatWasThere`). The production branch has no preview to remove.
    pub async fn remove_preview(
        &self,
        project: &Project,
        branch: &str,
        by: String,
    ) -> Result<PreviewRemoval, DeployError> {
        check(branch, None)?;
        if branch == project.production_branch {
            return Err(DeployError::ProductionBranch(branch.to_owned()));
        }
        let all = self.store.revisions(&project.id).await?;
        let newest = all.into_iter().find(|r| r.branch == branch && r.promoted_from.is_none());
        let newest = newest.ok_or_else(|| DeployError::NeverDeployed(branch.to_owned()))?.id;
        let before = self.store.alias(&project.id).await?;
        let removed = Removed { at: self.clock.now(), by };
        let removed = self.store.remove_branch(&project.id, branch, Some(&newest), removed).await?;
        // Removed now, so nothing may fail any more: where the alias cannot be read again, as it stood just before.
        let alias = self.store.alias(&project.id).await.unwrap_or(before);
        let kept = removed.iter().filter(|id| alias.retains(id)).cloned().collect();
        Ok(PreviewRemoval { removed, kept })
    }
}
