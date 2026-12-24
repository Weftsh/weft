//! Where a project's environment variables are kept, sealed: Postgres in production, memory in tests.

use std::future::Future;

use weft_domain::{EnvName, EnvTarget, ProjectId, ServiceId, Timestamp};

/// One variable's value in one environment, as stored: only ever sealed (`Sealer`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredEnv {
    pub name: EnvName,
    pub target: EnvTarget,
    pub sealed: Vec<u8>,
    /// When true, never opened for a person (decision 0200); builds still get the sealed value.
    pub write_only: bool,
    /// The marketplace service whose link wrote it (decision 0214); none for a value the team set, which no link takes
    /// the place of and no unlink takes away.
    pub service: Option<ServiceId>,
    pub updated_at: Timestamp,
}

/// The same with no value in it: what a list shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedEnv {
    pub name: EnvName,
    pub target: EnvTarget,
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
/// - `set` stores a name's value for one environment, replacing the one that environment had, whoever wrote that.
///   A marketplace service's own are written and taken away by `MarketplaceStore`, with the link they belong to.
/// - `unset` removes a name from every environment, and says whether it was there.
/// - `unset_target` removes a name from one environment only.
/// - `list` returns every stored value, sorted by name, then production before preview.
/// - `names` returns the same in the same order without the values, which it does not read, sealed or not.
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

    fn unset_target(
        &self,
        project: &ProjectId,
        name: &EnvName,
        target: EnvTarget,
    ) -> impl Future<Output = Result<bool, EnvStoreError>> + Send;

    fn list(&self, project: &ProjectId)
    -> impl Future<Output = Result<Vec<StoredEnv>, EnvStoreError>> + Send;

    fn names(&self, project: &ProjectId)
    -> impl Future<Output = Result<Vec<NamedEnv>, EnvStoreError>> + Send;
}
