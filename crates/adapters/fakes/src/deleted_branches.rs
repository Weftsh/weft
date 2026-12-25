//! The removals that wait for deleted branches, in memory (decision 0258): each step is under the deployments' one lock.

use std::collections::BTreeMap;

use weft_domain::{ProjectId, Removed, Revision, RevisionId, Timestamp, WaitingRemoval};
use weft_ports::{DeletedBranches, DeploymentStoreError};

use crate::{MemoryDeployments, lock};

impl DeletedBranches for MemoryDeployments {
    async fn branch_deleted(
        &self,
        project: &ProjectId,
        branch: &str,
        due: Timestamp,
    ) -> Result<(), DeploymentStoreError> {
        let mut data = lock(&self.0);
        let its = |r: &&Revision| r.branch == branch && r.promoted_from.is_none() && r.removed.is_none();
        let newest = data.revisions.get(project).and_then(|all| all.iter().rfind(its)).map(|r| r.id.clone());
        if let Some(newest) = newest {
            data.waiting
                .entry((project.clone(), branch.to_owned()))
                .or_insert(WaitingRemoval { newest, due });
        }
        Ok(())
    }

    async fn branch_pushed(&self, project: &ProjectId, branch: &str) -> Result<(), DeploymentStoreError> {
        lock(&self.0).waiting.remove(&(project.clone(), branch.to_owned()));
        Ok(())
    }

    async fn waiting_removals(
        &self,
        project: &ProjectId,
    ) -> Result<BTreeMap<String, WaitingRemoval>, DeploymentStoreError> {
        let data = lock(&self.0);
        let its = data.waiting.iter().filter(|((of, _), _)| of == project);
        Ok(its.map(|((_, branch), removal)| (branch.clone(), removal.clone())).collect())
    }

    async fn add_pushed(&self, revision: Revision) -> Result<(), DeploymentStoreError> {
        let mut data = lock(&self.0);
        data.waiting.remove(&(revision.project.clone(), revision.branch.clone()));
        data.add(revision);
        Ok(())
    }

    async fn add_unless_waiting(&self, revision: Revision) -> Result<bool, DeploymentStoreError> {
        let mut data = lock(&self.0);
        if data.waiting.contains_key(&(revision.project.clone(), revision.branch.clone())) {
            return Ok(false);
        }
        data.add(revision);
        Ok(true)
    }

    async fn due_removals(&self, now: Timestamp) -> Result<Vec<(ProjectId, String)>, DeploymentStoreError> {
        let data = lock(&self.0);
        let mut due: Vec<_> = data.waiting.iter().filter(|(_, removal)| removal.due <= now).collect();
        due.sort_by_key(|(_, removal)| removal.due);
        Ok(due.into_iter().map(|(of, _)| of.clone()).collect())
    }

    async fn remove_due(
        &self,
        project: &ProjectId,
        branch: &str,
        removed: Removed,
    ) -> Result<Vec<RevisionId>, DeploymentStoreError> {
        let mut data = lock(&self.0);
        let of = (project.clone(), branch.to_owned());
        let Some(removal) = data.waiting.get(&of).filter(|r| r.due <= removed.at).cloned() else {
            return Ok(Vec::new());
        };
        let marked = data.remove(project, branch, Some(&removal.newest), &removed)?;
        data.waiting.remove(&of);
        Ok(marked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::deleted_branches_contract!((MemoryDeployments::default(), ()));
}
