//! Where the control plane keeps the cloud accounts a team connected and the servers it created in them
//! (decision 0021).

use std::collections::BTreeSet;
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
    /// The team keeps a server there that the account was not checked against (`connect_checked`).
    ServerSince,
}

/// What became of a place asked for a server about to be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reserved {
    Kept,
    /// The account keeps as many servers as its limit.
    AtLimit,
    /// The account that was read is no longer the team's: another, or the same with another token, took its place, or none.
    Replaced,
    /// The team holds as many servers as it may without a plan (decision 0087).
    NeedsPlan(NeedsPlan),
}

/// Whether an account was forgotten: never while its team keeps a server in it, which only its token removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disconnected {
    Done,
    /// The team keeps servers there, reserved or made.
    HasServers,
    /// The team has no account with that provider.
    NoAccount,
}

/// Cloud accounts, one per provider for each team, and the servers created in them (decision 0041). Every read
/// and change is one team's: another team's accounts and servers are never listed, changed or counted.
///
/// - `connect` keeps an account, replacing its team's earlier one for that provider, unless its limit is below
///   the servers the team keeps there (`BelowServers`, and nothing changes); `accounts` lists a team's by
///   provider; `teams` lists the teams with any account, in order.
/// - `connect_checked` is `connect` for an account whose token was `checked` against those servers: in the same step it
///   refuses while the team keeps another one there (`ServerSince`, and nothing changes), which the token may not see
///   (`specs/tla/ServerLifecycle.tla`, `must-fail-unchecked`).
/// - `accounts_of` lists what `accounts` answers for each of many teams, by team, then by provider: a team named twice
///   once, and no other team's. It answers the sealed tokens of all of them, so it is for a pass over every team alone:
///   whoever works for one team asks for that team's `accounts`.
/// - `disconnect` forgets an account, only while its team keeps no server in it: one step under the lock `reserve`
///   takes, so a server reserved at the same moment is refused, or refuses it.
/// - `reserve` is a compare-and-set against the account's limit as the store holds it (`specs/tla/CloudLimit.tla`):
///   it keeps a server about to be made only while its team keeps fewer servers in that account than its limit, and says
///   whether it did, so two that create at once never pass the limit together, nor one a limit lowered meanwhile. It is
///   given the account as it was `read`, whose token the server is made with, and refuses one connected anew since
///   (`Replaced`, told by its sealed token; `must-fail-stale`): a limit, a scaling mode or a size set since is no other
///   account. With a `cap` it is kept only while the team holds fewer servers than that as
///   well, wherever they came from, counted in the same step as `ServerStore::connect` counts them. Its `machine` is
///   none until `created`.
/// - `set_limit` changes an account's limit in one step with the same check as `connect`, under the lock `reserve` takes,
///   and its price where the account still makes the size, in the region, that `read` has, which the price was asked
///   for: a size changed since keeps the price that came with it.
/// - `created` keeps a server made in an account, or fills in the provider's id of one its team reserved;
///   `servers` lists a team's by id; `forget` drops one of the team's and says whether it was there
///   (`specs/tla/ServerLifecycle.tla`, `must-fail-crossteam`).
/// - `servers_of` lists what `servers` answers for each of many teams, by team, then by id: every one kept, reserved or
///   made, also one whose record in `ServerStore` is retired, until it is forgotten. A team named twice is read once,
///   and no other team's are listed.
/// - `set_scaling` changes an account's scaling mode, and says whether the team had such an account.
/// - `set_size` changes the size of the servers an account makes from now on (`None`: the size Weft picks), and what one
///   costs, and says whether the team has such an account in the region `read` has, where the size was looked for.
pub trait CloudStore: Send + Sync {
    fn connect(
        &self,
        account: CloudAccount,
    ) -> impl Future<Output = Result<LimitSet, CloudStoreError>> + Send;

    fn connect_checked(
        &self,
        account: CloudAccount,
        checked: &[ServerId],
    ) -> impl Future<Output = Result<LimitSet, CloudStoreError>> + Send;

    fn accounts(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<CloudAccount>, CloudStoreError>> + Send;

    /// This reads each team's `accounts`; a store that can answer in one read does so instead.
    fn accounts_of(
        &self,
        teams: &[TeamId],
    ) -> impl Future<Output = Result<Vec<CloudAccount>, CloudStoreError>> + Send {
        async move {
            let mut all = Vec::new();
            for team in teams.iter().collect::<BTreeSet<_>>() {
                all.extend(self.accounts(team).await?);
            }
            Ok(all)
        }
    }

    fn teams(&self) -> impl Future<Output = Result<Vec<TeamId>, CloudStoreError>> + Send;

    fn disconnect(
        &self,
        team: &TeamId,
        kind: CloudKind,
    ) -> impl Future<Output = Result<Disconnected, CloudStoreError>> + Send;

    fn reserve(
        &self,
        read: &CloudAccount,
        server: CloudServer,
        cap: Option<ServerCap>,
    ) -> impl Future<Output = Result<Reserved, CloudStoreError>> + Send;

    fn set_limit(
        &self,
        read: &CloudAccount,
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

    fn set_size(
        &self,
        read: &CloudAccount,
        size: Option<String>,
        price: Option<MonthlyPrice>,
    ) -> impl Future<Output = Result<bool, CloudStoreError>> + Send;

    fn servers(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<CloudServer>, CloudStoreError>> + Send;

    /// This reads each team's `servers`; a store that can answer in one read does so instead.
    fn servers_of(
        &self,
        teams: &[TeamId],
    ) -> impl Future<Output = Result<Vec<CloudServer>, CloudStoreError>> + Send {
        async move {
            let mut all = Vec::new();
            for team in teams.iter().collect::<BTreeSet<_>>() {
                all.extend(self.servers(team).await?);
            }
            Ok(all)
        }
    }

    fn forget(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> impl Future<Output = Result<bool, CloudStoreError>> + Send;
}
