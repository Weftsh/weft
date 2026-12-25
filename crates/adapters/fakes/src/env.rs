use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use weft_domain::{EnvName, EnvTarget, ProjectId};
use weft_ports::{EnvStore, EnvStoreError, NamedEnv, StoredEnv};

use crate::lock;

/// Each value by the project, the name and the environment it is for.
pub(crate) type EnvValues = BTreeMap<(ProjectId, EnvName, EnvTarget), StoredEnv>;

/// Every clone is the same store: `MemoryMarketplace` writes what a link does in the one the variables are read from.
#[derive(Debug, Clone, Default)]
pub struct MemoryEnv {
    pub(crate) values: Arc<Mutex<EnvValues>>,
    failing: Arc<Mutex<Option<String>>>,
}

impl EnvStore for MemoryEnv {
    async fn set(&self, project: &ProjectId, value: StoredEnv) -> Result<(), EnvStoreError> {
        self.reached()?;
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
        self.reached()?;
        Ok(lock(&self.values).iter().filter(|((p, _, _), _)| p == project).map(|(_, v)| v.clone()).collect())
    }

    async fn names(&self, project: &ProjectId) -> Result<Vec<NamedEnv>, EnvStoreError> {
        let named = |StoredEnv { name, target, write_only, updated_at, .. }| NamedEnv {
            name,
            target,
            write_only,
            updated_at,
        };
        Ok(self.list(project).await?.into_iter().map(named).collect())
    }
}

impl MemoryEnv {
    /// Makes every later write of a value, and every read, fail, saying `words`: a database's own can quote what it was
    /// given.
    pub fn fail_saying(&self, words: &str) {
        *lock(&self.failing) = Some(words.to_owned());
    }

    fn reached(&self) -> Result<(), EnvStoreError> {
        lock(&self.failing).clone().map_or(Ok(()), |words| Err(EnvStoreError::Unavailable(words)))
    }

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
