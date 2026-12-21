//! Where a project's environment variables are kept, sealed: Postgres in production, memory in tests.

use std::future::Future;

use weft_domain::{EnvName, EnvTarget, ProjectId, Timestamp};

/// One variable's value in one environment, as stored: only ever sealed (`Sealer`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredEnv {
    pub name: EnvName,
    pub target: EnvTarget,
    pub sealed: Vec<u8>,
    /// When true, never opened for a person (decision 0200); builds still get the sealed value.
    pub write_only: bool,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnvStoreError {
    #[error("the variable store is unavailable: {0}")]
    Unavailable(String),
}

/// A project's variables: at most one value per name and environment, so `API_URL` can hold one value for
/// production and another for previews.
///
/// - `set` stores a name's value for one environment, replacing the one that environment had.
/// - `unset` removes a name from every environment, and says whether it was there.
/// - `unset_in` removes it from one, and says whether it had a value there.
/// - `list` returns every stored value, sorted by name, then production before preview.
pub trait EnvStore: Send + Sync {
    fn set(
        &self,
        project: &ProjectId,
        value: StoredEnv,
    ) -> impl Future<Output = Result<(), EnvStoreError>> + Send;

    fn unset(
        &self,
        project: &ProjectId,
        name: &EnvName,
    ) -> impl Future<Output = Result<bool, EnvStoreError>> + Send;

    /// Forgets `name` in `target` alone; whether it had a value there.
    fn unset_in(
        &self,
        project: &ProjectId,
        name: &EnvName,
        target: EnvTarget,
    ) -> impl Future<Output = Result<bool, EnvStoreError>> + Send;

    fn list(&self, project: &ProjectId)
    -> impl Future<Output = Result<Vec<StoredEnv>, EnvStoreError>> + Send;
}
