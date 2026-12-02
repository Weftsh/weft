//! Where the control plane keeps the cloud accounts a team connected and the servers it created in them
//! (decision 0021).

use std::future::Future;

use weft_domain::{CloudAccount, CloudKind, CloudServer, ScalingMode, ServerId, TeamId};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CloudStoreError {
    #[error("cloud accounts are unavailable: {0}")]
    Unavailable(String),
}

/// Cloud accounts, one per provider for each team, and the servers created in them (decision 0041). Every read
/// and change is one team's: another team's accounts and servers are never listed, changed or counted.
///
/// - `connect` keeps an account, replacing its team's earlier one for that provider; `accounts` lists a
///   team's by provider; `teams` lists the teams with any account, in order; `disconnect` forgets one and says
///   whether there was one.
/// - `reserve` is a compare-and-set against the account's limit (`specs/tla/Autoscaler.tla`): it keeps a
///   server about to be made only while fewer than `max` servers of its team and kind are kept, and says
///   whether it did, so two that create at once never pass the limit together. Its `machine` may be empty
///   until `created`.
/// - `created` keeps a server made in an account, or fills in the provider's id of one its team reserved;
///   `servers` lists a team's by id; `forget` drops one of the team's and says whether it was there
///   (`specs/tla/ServerLifecycle.tla`, `must-fail-crossteam`).
/// - `set_scaling` changes an account's scaling mode, and says whether the team had such an account.
pub trait CloudStore: Send + Sync {
    fn connect(&self, account: CloudAccount) -> impl Future<Output = Result<(), CloudStoreError>> + Send;

    fn accounts(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<CloudAccount>, CloudStoreError>> + Send;

    fn teams(&self) -> impl Future<Output = Result<Vec<TeamId>, CloudStoreError>> + Send;

    fn disconnect(
        &self,
        team: &TeamId,
        kind: CloudKind,
    ) -> impl Future<Output = Result<bool, CloudStoreError>> + Send;

    fn reserve(
        &self,
        server: CloudServer,
        max: u32,
    ) -> impl Future<Output = Result<bool, CloudStoreError>> + Send;

    fn created(&self, server: CloudServer) -> impl Future<Output = Result<(), CloudStoreError>> + Send;

    fn set_scaling(
        &self,
        team: &TeamId,
        kind: CloudKind,
        mode: ScalingMode,
    ) -> impl Future<Output = Result<bool, CloudStoreError>> + Send;

    fn servers(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<CloudServer>, CloudStoreError>> + Send;

    fn forget(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> impl Future<Output = Result<bool, CloudStoreError>> + Send;
}
