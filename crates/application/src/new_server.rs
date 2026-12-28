//! How much memory a server would have that Weft made in a team's cloud account now, and what an app would take of it
//! (decision 1678). No server is added for an app that it could not hold.

use weft_domain::memory_moves::NewServerMemory;
use weft_domain::{CloudAccount, CloudKind, CloudServer, EnvTarget, Need, ScalingMode, ServerRecord};
use weft_ports::{Clock, CloudStore, CloudStoreError, ComputeProvider, Ids, OfferedSize, Sealer};

use crate::clouds::Clouds;
use crate::placing::WhereTo;

/// The part of what a provider lists for a size that a server of it may not report, since its kernel keeps some: one in
/// this many.
const KEPT_BACK: u64 = 8;

/// What the autoscaler would add to a team's servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Adds {
    /// Nothing: the team has no account, or none that it scales.
    Nothing,
    /// A server, and nobody says how large.
    Unknown,
    Server(NewServerMemory),
}

impl<S: CloudStore, X: Sealer + ?Sized, I: Ids + ?Sized, C: Clock + ?Sized> Clouds<'_, S, X, I, C> {
    /// The megabytes a server made in `account` now would have for apps: what the newest of `made` of the account's size
    /// reported, by `records`, else a little less than the provider lists for that size, which it is asked for only then.
    /// `None` where neither says. Why a provider said nothing is not told here: it is as it is asked for the server.
    pub async fn new_server_mb(
        &self,
        provider: &impl ComputeProvider,
        account: &CloudAccount,
        made: &[CloudServer],
        records: &[ServerRecord],
    ) -> Option<u64> {
        self.new_server(Some(provider), account, made, records).await.map(NewServerMemory::megabytes)
    }

    /// The memory of a server that the autoscaler would add for the team now, whose servers are as `to` was read, for the
    /// words of a deploy that waits. `None` where it adds none, with no account or none that it scales, and where nobody
    /// says. A provider is asked only as `provider_for` gives one: what asks for a list gives none.
    pub async fn next_server<'p, P: ComputeProvider + 'p>(
        &self,
        to: &WhereTo,
        provider_for: impl Fn(CloudKind) -> Option<&'p P>,
    ) -> Result<Option<NewServerMemory>, CloudStoreError> {
        Ok(match self.adds(&to.records, provider_for).await? {
            Adds::Server(memory) => Some(memory),
            Adds::Nothing | Adds::Unknown => None,
        })
    }

    /// The same, of a team whose servers `records` are, and whether it is none that is added or one nobody can tell of.
    pub(crate) async fn adds<'p, P: ComputeProvider + 'p>(
        &self,
        records: &[ServerRecord],
        provider_for: impl Fn(CloudKind) -> Option<&'p P>,
    ) -> Result<Adds, CloudStoreError> {
        let accounts = self.store.accounts(self.team).await?;
        let Some(account) = scaled(&accounts) else { return Ok(Adds::Nothing) };
        let made = self.store.servers(self.team).await?;
        let new = self.new_server(provider_for(account.kind), account, &made, records).await;
        Ok(new.map_or(Adds::Unknown, Adds::Server))
    }

    async fn new_server(
        &self,
        provider: Option<&impl ComputeProvider>,
        account: &CloudAccount,
        made: &[CloudServer],
        records: &[ServerRecord],
    ) -> Option<NewServerMemory> {
        if let Some(reported) = reported_mb(account, made, records) {
            return Some(NewServerMemory::Reported(reported));
        }
        let provider = provider?;
        let token = self.token(account).ok()?;
        let offered = provider.sizes(&token, &account.region).await.ok()?;
        listed_mb(account, &offered).map(NewServerMemory::Listed)
    }
}

/// The one of a team's `accounts` that the autoscaler adds servers in, or says it would.
pub(crate) fn scaled(accounts: &[CloudAccount]) -> Option<&CloudAccount> {
    accounts.iter().find(|account| account.scaling != ScalingMode::Off)
}

/// What the newest server made in `account`, of its size, that has said how much memory it has said.
fn reported_mb(account: &CloudAccount, made: &[CloudServer], records: &[ServerRecord]) -> Option<u64> {
    let reported = |server: &CloudServer| records.iter().find(|r| r.id == server.id)?.memory_mb;
    made.iter()
        .filter(|server| server.kind == account.kind && server.size.as_deref() == Some(account.size()))
        .filter_map(|server| Some((server.created_at, reported(server)?)))
        .max_by_key(|(made_at, _)| *made_at)
        .map(|(_, memory_mb)| memory_mb)
}

/// What a server of `account`'s size reports at the least, by what the provider `offered`.
fn listed_mb(account: &CloudAccount, offered: &[OfferedSize]) -> Option<u64> {
    let listed = u64::from(offered.iter().find(|size| size.slug == account.size())?.memory_mb);
    Some(listed.saturating_sub(listed / KEPT_BACK))
}

/// What an app that finds no room would take on an empty server of `new_server_mb` whose agent takes figures, `None`
/// where it does not fit there: its `memory_mb`, or, `stranded` on a failed server, what every app of its environment gets
/// where that is all that fits, as `weft_domain::failover::lands` gives it. All of its own where the size is not known.
pub(crate) fn memory_on_new(
    environment: EnvTarget,
    memory_mb: u64,
    stranded: bool,
    new_server_mb: Option<u64>,
) -> Option<u64> {
    let Some(size_mb) = new_server_mb else { return Some(memory_mb) };
    let least_mb = stranded.then(|| Need::for_environment(environment).memory_mb);
    [Some(memory_mb), least_mb].into_iter().flatten().find(|mb| *mb <= size_mb)
}

#[cfg(test)]
#[path = "new_server_tests.rs"]
mod tests;
