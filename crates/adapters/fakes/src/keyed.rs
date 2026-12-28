//! Which key each server and each revision's app holds, in memory (decision 0176).

use std::collections::BTreeSet;

use weft_domain::{ProjectId, RevisionId, ServerId, Standing};
use weft_ports::{
    DeploymentStore, DeploymentStoreError, InService, KeyId, KeyedRevisions, KeyedServers, ServerOnKey,
    ServerStoreError,
};

use crate::{MemoryDeployments, MemoryServers, lock};

impl KeyedServers for MemoryServers {
    async fn key_server(&self, server: &ServerId, key: &KeyId) -> Result<bool, ServerStoreError> {
        if !lock(&self.0).contains_key(server) {
            return Ok(false);
        }
        lock(&self.6).insert(server.clone(), key.clone());
        Ok(true)
    }

    async fn servers_off(&self, key: &KeyId) -> Result<Vec<ServerOnKey>, ServerStoreError> {
        let keys = lock(&self.6).clone();
        Ok(lock(&self.0)
            .values()
            .filter(|record| record.standing != Standing::Retired && keys.get(&record.id) != Some(key))
            .map(|record| ServerOnKey { server: record.id.clone(), team: record.team.clone() })
            .collect())
    }
}

impl MemoryDeployments {
    /// The key a revision of `project` was given does not read back from now on (`true`), or does again (`false`).
    pub fn unread_key(&self, project: &ProjectId, unread: bool) {
        let rows = &mut lock(&self.0).unread_keys;
        if unread {
            rows.insert(project.clone())
        } else {
            rows.remove(project)
        };
    }
}

impl KeyedRevisions for MemoryDeployments {
    async fn key_revision(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        key: &KeyId,
    ) -> Result<(), DeploymentStoreError> {
        let mut data = lock(&self.0);
        let known = data.revisions.get(project).is_some_and(|all| all.iter().any(|r| &r.id == revision));
        if !known {
            return Err(DeploymentStoreError::UnknownRevision(revision.clone()));
        }
        data.keys.insert(revision.clone(), key.clone());
        Ok(())
    }

    async fn revision_key(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> Result<Option<KeyId>, DeploymentStoreError> {
        let data = lock(&self.0);
        if data.unread_keys.contains(project) {
            let why = "a row in `revisions` does not read back";
            return Err(DeploymentStoreError::Unavailable(why.to_owned()));
        }
        let known = data.revisions.get(project).is_some_and(|all| all.iter().any(|r| &r.id == revision));
        Ok(known.then(|| data.keys.get(revision).cloned()).flatten())
    }

    async fn in_service_off(&self, key: &KeyId) -> Result<Vec<InService>, DeploymentStoreError> {
        let projects: Vec<ProjectId> = lock(&self.0).revisions.keys().cloned().collect();
        let keys = lock(&self.0).keys.clone();
        let mut off = BTreeSet::new();
        for routed in self.routed(&projects).await? {
            let ready = routed.ready.into_iter().map(|revision| revision.id);
            for revision in routed.production.into_iter().chain(ready) {
                if keys.get(&revision) != Some(key) {
                    off.insert((routed.project.clone(), revision));
                }
            }
        }
        Ok(off.into_iter().map(|(project, revision)| InService { project, revision }).collect())
    }
}
