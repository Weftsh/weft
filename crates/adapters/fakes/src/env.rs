use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use weft_domain::{EnvName, EnvTarget, ProjectId};
use weft_ports::{EnvStore, EnvStoreError, StoredEnv};

use crate::lock;

/// Each value by the project, the name and the environment it is for.
pub(crate) type EnvValues = BTreeMap<(ProjectId, EnvName, EnvTarget), StoredEnv>;

/// Every clone is the same store: `MemoryMarketplace` writes what a link does in the one the variables are read from.
#[derive(Debug, Clone, Default)]
pub struct MemoryEnv {
    pub(crate) values: Arc<Mutex<EnvValues>>,
}

impl EnvStore for MemoryEnv {
    async fn set(&self, project: &ProjectId, value: StoredEnv) -> Result<(), EnvStoreError> {
        lock(&self.values).insert((project.clone(), value.name.clone(), value.target), value);
        Ok(())
    }

    async fn unset(&self, project: &ProjectId, name: &EnvName) -> Result<bool, EnvStoreError> {
        let mut values = lock(&self.values);
        let before = values.len();
        values.retain(|(p, n, _), _| !(p == project && n == name));
        Ok(values.len() != before)
    }

    async fn unset_target(
        &self,
        project: &ProjectId,
        name: &EnvName,
        target: EnvTarget,
    ) -> Result<bool, EnvStoreError> {
        Ok(lock(&self.values).remove(&(project.clone(), name.clone(), target)).is_some())
    }

    async fn list(&self, project: &ProjectId) -> Result<Vec<StoredEnv>, EnvStoreError> {
        Ok(lock(&self.values).iter().filter(|((p, _, _), _)| p == project).map(|(_, v)| v.clone()).collect())
    }
}

impl MemoryEnv {
    /// Forgets the project's variables, for deleting it (decision 0193).
    pub fn forget_project(&self, project: &ProjectId) {
        lock(&self.values).retain(|(of, _, _), _| of != project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::env_store_contract!((MemoryEnv::default(), ()));
}
