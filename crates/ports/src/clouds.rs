//! Where the control plane keeps the cloud accounts a team connected and the servers it created in them
//! (decision 0021).

use std::future::Future;

use weft_domain::{
    CloudAccount, CloudKind, CloudServer, MonthlyPrice, NeedsPlan, ScalingMode, ServerCap, ServerId, TeamId,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CloudStoreError {
    #[error("cloud accounts are unavailable: {0}")]
    Unavailable(String),
}

/// Whether an account's limit was set: never below the servers its team keeps there (decision 0073).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitSet {
    Set,
    /// The team has no account with that provider.
    NoAccount,
    /// The team keeps more servers there than the limit asked for: this many.
    BelowServers(u32),
}

/// What became of a place asked for a server about to be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reserved {
    Kept,
    /// The account keeps as many servers as its limit, or the team has no such account.
    AtLimit,
    /// The team holds as many servers as it may without a plan (decision 0087).
    NeedsPlan(NeedsPlan),
}

/// Cloud accounts, one per provider for each team, and the servers created in them (decision 0041). Every read
/// and change is one team's: another team's accounts and servers are never listed, changed or counted.
///
/// - `connect` keeps an account, replacing its team's earlier one for that provider, unless its limit is below
///   the servers the team keeps there (`BelowServers`, and nothing changes); `accounts` lists a team's by
///   provider; `teams` lists the teams with any account, in order; `disconnect` forgets one and says whether
///   there was one.
/// - `reserve` is a compare-and-set against the account's limit as the store holds it (`specs/tla/CloudLimit.tla`):
///   it keeps a server about to be made only while its team has an account of that kind and keeps fewer servers
///   there than its limit, and says whether it did, so two that create at once never pass the limit together,
///   nor one a limit lowered meanwhile. With a `cap` it is kept only while the team holds fewer servers than that as
///   well, wherever they came from, counted in the same step as `ServerStore::connect` counts them. Its `machine` may
///   be empty until `created`.
/// - `set_limit` changes an account's limit and its price in one step with the same check as `connect`, under the
///   lock `reserve` takes.
/// - `created` keeps a server made in an account, or fills in the provider's id of one its team reserved;
///   `servers` lists a team's by id; `forget` drops one of the team's and says whether it was there
///   (`specs/tla/ServerLifecycle.tla`, `must-fail-crossteam`).
/// - `set_scaling` changes an account's scaling mode, and says whether the team had such an account.
/// - `set_size` changes the size of the servers an account makes from now on, and what one costs, and says whether
///   the team had such an account.
pub trait CloudStore: Send + Sync {
    fn connect(
        &self,
        account: CloudAccount,
    ) -> impl Future<Output = Result<LimitSet, CloudStoreError>> + Send;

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
        cap: Option<ServerCap>,
    ) -> impl Future<Output = Result<Reserved, CloudStoreError>> + Send;

    fn set_limit(
        &self,
        team: &TeamId,
        kind: CloudKind,
        max: u32,
        price: Option<MonthlyPrice>,
    ) -> impl Future<Output = Result<LimitSet, CloudStoreError>> + Send;

    fn created(&self, server: CloudServer) -> impl Future<Output = Result<(), CloudStoreError>> + Send;

    fn set_scaling(
        &self,
        team: &TeamId,
        kind: CloudKind,
        mode: ScalingMode,
    ) -> impl Future<Output = Result<bool, CloudStoreError>> + Send;

    /// Changes the size of the servers the team's account with `kind` makes from now on (`None`: the size Weft
    /// picks) and what one costs, and says whether the team had such an account.
    fn set_size(
        &self,
        team: &TeamId,
        kind: CloudKind,
        size: Option<String>,
        price: Option<MonthlyPrice>,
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
