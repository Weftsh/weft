//! Where the control plane keeps the cloud accounts a team connected and the servers it created in them
//! (decision 0021).

use std::future::Future;

use weft_domain::{CloudAccount, CloudKind, CloudServer, ScalingMode, ServerId};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CloudStoreError {
    #[error("cloud accounts are unavailable: {0}")]
    Unavailable(String),
}

/// Cloud accounts, one per provider, and the servers created in them.
///
/// - `connect` keeps an account, replacing the team's earlier one for that provider; `accounts` lists them
///   by provider; `disconnect` forgets one and says whether there was one.
/// - `reserve` is a compare-and-set against the account's limit (`specs/tla/Autoscaler.tla`): it keeps a
///   server about to be made only while fewer than `max` servers of its kind are kept, and says whether it did,
///   so two that create at once never pass the limit together. Its `machine` may be empty until `created`.
/// - `created` keeps a server made in an account, or fills in the provider's id of one reserved; `servers`
///   lists them by id; `forget` drops one and says whether it was there.
/// - `set_scaling` changes an account's scaling mode, and says whether there was such an account.
pub trait CloudStore: Send + Sync {
    fn connect(&self, account: CloudAccount) -> impl Future<Output = Result<(), CloudStoreError>> + Send;

    fn accounts(&self) -> impl Future<Output = Result<Vec<CloudAccount>, CloudStoreError>> + Send;

    fn disconnect(&self, kind: CloudKind) -> impl Future<Output = Result<bool, CloudStoreError>> + Send;

    fn reserve(
        &self,
        server: CloudServer,
        max: u32,
    ) -> impl Future<Output = Result<bool, CloudStoreError>> + Send;

    fn created(&self, server: CloudServer) -> impl Future<Output = Result<(), CloudStoreError>> + Send;

    fn set_scaling(
        &self,
        kind: CloudKind,
        mode: ScalingMode,
    ) -> impl Future<Output = Result<bool, CloudStoreError>> + Send;

    fn servers(&self) -> impl Future<Output = Result<Vec<CloudServer>, CloudStoreError>> + Send;

    fn forget(&self, server: &ServerId) -> impl Future<Output = Result<bool, CloudStoreError>> + Send;
}
