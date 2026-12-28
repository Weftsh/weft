use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use weft_domain::{ProductionKey, ProjectId, RevisionId, Rotation, Timestamp};
use weft_ports::{AppKeyStore, AppKeyStoreError};

use crate::lock;

/// Every project's production key and what each revision was given, in memory.
#[derive(Debug, Default)]
pub struct MemoryAppKeys {
    production: Mutex<BTreeMap<ProjectId, ProductionKey>>,
    given: Mutex<BTreeMap<(ProjectId, RevisionId), u32>>,
    /// The projects of which what a revision was given does not read back (`unread_given`).
    unread: Mutex<BTreeSet<ProjectId>>,
}

impl AppKeyStore for MemoryAppKeys {
    async fn production(&self, project: &ProjectId) -> Result<ProductionKey, AppKeyStoreError> {
        Ok(lock(&self.production).get(project).cloned().unwrap_or_default())
    }

    async fn rotate(
        &self,
        project: &ProjectId,
        by: &str,
        at: Timestamp,
    ) -> Result<ProductionKey, AppKeyStoreError> {
        let mut production = lock(&self.production);
        let key = production.entry(project.clone()).or_default();
        key.generation = key.generation.saturating_add(1);
        key.rotated = Some(Rotation { by: by.to_owned(), at });
        Ok(key.clone())
    }

    async fn give(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        generation: u32,
    ) -> Result<u32, AppKeyStoreError> {
        Ok(*lock(&self.given).entry((project.clone(), revision.clone())).or_insert(generation))
    }

    async fn given(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> Result<Option<u32>, AppKeyStoreError> {
        if lock(&self.unread).contains(project) {
            let why = "a row in `app_key_given` does not read back";
            return Err(AppKeyStoreError::Unavailable(why.to_owned()));
        }
        Ok(lock(&self.given).get(&(project.clone(), revision.clone())).copied())
    }
}

impl MemoryAppKeys {
    /// What a revision of `project` was given does not read back from now on (`true`), or does again (`false`).
    pub fn unread_given(&self, project: &ProjectId, unread: bool) {
        let mut rows = lock(&self.unread);
        if unread {
            rows.insert(project.clone())
        } else {
            rows.remove(project)
        };
    }

    /// Forgets how often the project's production key was rotated and what its revisions were given, for deleting
    /// it (decision 0193).
    pub fn forget_project(&self, project: &ProjectId) {
        lock(&self.production).remove(project);
        lock(&self.given).retain(|(of, _), _| of != project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::app_key_store_contract!((MemoryAppKeys::default(), ()));
}
