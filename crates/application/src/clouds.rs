//! Cloud accounts and the servers Weft creates in them (decision 0021). A server is created with the install
//! script as its cloud-init, so it installs Weft on its first boot with no SSH, and its agent dials out as an
//! SSH-installed one does. The account's token is checked when it is connected and kept sealed.

use weft_domain::{
    CloudAccount, CloudKind, CloudServer, LARGEST_LIMIT, MonthlyPrice, ScalingMode, ServerId, TeamId,
    machine_name, raised, unsettled,
};
use weft_ports::{
    Clock, CloudStore, CloudStoreError, ComputeProvider, Ids, LimitSet, Machine, NewMachine, ProviderError,
    Sealer,
};

use crate::install::UnsafeSetting;
use crate::server_install::Release;

/// Every server Weft makes carries this tag, and it lists and removes only those.
pub const CLOUD_TAG: &str = "weft";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CloudError {
    #[error("{0} is not connected: connect it with `weft clouds connect {0} --region <region>`")]
    NotConnected(&'static str),
    #[error("`{0}` is not a region name")]
    InvalidRegion(String),
    #[error("`{region}` is not a region where {kind} makes Weft's servers ({size}): {}", offered_in(.offered))]
    NoSuchRegion { kind: &'static str, region: String, size: &'static str, offered: Vec<String> },
    /// The provider would not take the token: a wrong one, one that ran out, or one missing a permission Weft's
    /// calls need. Says what to make in its place (decision 0171).
    #[error("{kind} refused the token: {said}. {needs}")]
    TokenRefused { kind: &'static str, said: String, needs: &'static str },
    #[error("max servers must be a number from 1 to {LARGEST_LIMIT}, not `{0}`")]
    InvalidLimit(String),
    #[error(
        "{kind} is at its limit of {limit} for the servers Weft runs there: raise it with `weft clouds limit {kind} \
         {}`", raised(*.limit)
    )]
    AtLimit { kind: &'static str, limit: u32 },
    #[error("{kind} runs {running} of Weft's servers: set at least {running}, or remove servers first")]
    BelowServers { kind: &'static str, running: u32 },
    #[error("{0} still runs servers Weft made: destroy them first with `weft servers destroy <id>`")]
    HasServers(&'static str),
    #[error("no server {0} that Weft created in a cloud")]
    NoSuchServer(String),
    #[error(
        "{server} carries the edge address {address}: the next look at the edge, within a minute, hands it to \
         another server, and {server} can be destroyed then"
    )]
    InEdge { server: String, address: core::net::IpAddr },
    #[error("{kind} holds the edge address {address}, which only its token gives back: {}", holding(.until.as_deref()))]
    HoldsEdge { kind: &'static str, address: core::net::IpAddr, until: Option<String> },
    #[error(transparent)]
    Provider(#[from] ProviderError),
    #[error(transparent)]
    Unsafe(#[from] UnsafeSetting),
    #[error("the account's token does not open: it was sealed under another WEFT_SECRET_KEY")]
    TokenDoesNotOpen,
    #[error("cloud accounts are unavailable right now: {0}")]
    Unavailable(String),
    #[error(
        "{kind} did not answer in time ({detail}), so {server} may have been made: it keeps its place under the \
         limit, and the autoscaler asks {kind} what it holds within 10 minutes. `weft activity` will say"
    )]
    Unanswered { kind: &'static str, server: String, detail: String },
}

impl From<CloudStoreError> for CloudError {
    fn from(error: CloudStoreError) -> Self {
        match error {
            CloudStoreError::Unavailable(detail) => Self::Unavailable(detail),
        }
    }
}

/// What a sealed token is bound to: it opens for this team's account with this provider alone.
pub(crate) fn token_context(team: &TeamId, kind: CloudKind) -> String {
    format!("cloud-token/{}/{}", team.as_str(), kind.as_str())
}

/// What tokens were bound to before accounts were a team's: every such account is the first team's.
pub(crate) fn first_teams_old_context(team: &TeamId, kind: CloudKind) -> Option<String> {
    (team == &TeamId::first()).then(|| format!("cloud-token/{}", kind.as_str()))
}

/// One team's cloud accounts and the servers Weft made in them (decision 0041): it reads, makes and removes
/// only that team's, with that team's tokens.
#[derive(Debug)]
pub struct Clouds<'a, S, X: ?Sized, I: ?Sized, C: ?Sized> {
    pub team: &'a TeamId,
    pub store: &'a S,
    pub sealer: &'a X,
    pub ids: &'a I,
    pub clock: &'a C,
}

impl<S: CloudStore, X: Sealer + ?Sized, I: Ids + ?Sized, C: Clock + ?Sized> Clouds<'_, S, X, I, C> {
    /// Connects `kind` with `token`, checked by listing the account's servers before it is kept.
    pub async fn connect(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        region: &str,
        max_servers: &str,
        token: &str,
    ) -> Result<CloudAccount, CloudError> {
        let region = region.trim().to_ascii_lowercase();
        if region.is_empty()
            || region.len() > 40
            || !region.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return Err(CloudError::InvalidRegion(region));
        }
        let max_servers = limit(max_servers)?;
        provider.list(token.trim(), CLOUD_TAG).await.map_err(|e| refused(kind, e))?;
        // Checked against where the provider makes Weft's size, so an account is never kept in a region whose
        // every server the provider would refuse (decision 0171).
        let offered = provider.regions(token.trim(), kind.size()).await.map_err(|e| refused(kind, e))?;
        if !offered.contains(&region) {
            return Err(CloudError::NoSuchRegion { kind: kind.as_str(), region, size: kind.size(), offered });
        }
        let price = priced(provider, token.trim(), &region, kind).await;
        // Connecting again (a new token, a new limit) keeps how the account is scaled.
        let scaling =
            self.store.accounts(self.team).await?.into_iter().find(|a| a.kind == kind).map(|a| a.scaling);
        let account = CloudAccount {
            team: self.team.clone(),
            kind,
            region,
            max_servers,
            scaling: scaling.unwrap_or_default(),
            sealed_token: self.sealer.seal(token.trim(), &token_context(self.team, kind)),
            created_at: self.clock.now(),
            price,
        };
        set(kind, self.store.connect(account.clone()).await?)?;
        Ok(account)
    }

    /// Sets `kind`'s limit without its token (decision 0073), never below the servers Weft keeps there, and reads
    /// what a server costs again: the account as it now stands.
    pub async fn set_limit(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        max_servers: &str,
    ) -> Result<CloudAccount, CloudError> {
        let max_servers = limit(max_servers)?;
        let account = self.store.accounts(self.team).await?.into_iter().find(|a| a.kind == kind);
        let account = account.ok_or(CloudError::NotConnected(kind.as_str()))?;
        // A token that does not open reads no price: the limit is set all the same, its cost unknown.
        let price = match self.token(&account) {
            Ok(token) => priced(provider, &token, &account.region, kind).await,
            Err(_) => None,
        };
        set(kind, self.store.set_limit(self.team, kind, max_servers, price.clone()).await?)?;
        Ok(CloudAccount { max_servers, price, ..account })
    }

    /// The connected accounts, each with the servers Weft made in it.
    pub async fn accounts(&self) -> Result<Vec<(CloudAccount, Vec<CloudServer>)>, CloudError> {
        let servers = self.store.servers(self.team).await?;
        let accounts = self.store.accounts(self.team).await?;
        Ok(accounts
            .into_iter()
            .map(|account| {
                let made = servers.iter().filter(|s| s.kind == account.kind).cloned().collect();
                (account, made)
            })
            .collect())
    }

    /// Forgets `kind`'s account, once Weft runs no servers in it.
    pub async fn disconnect(&self, kind: CloudKind) -> Result<(), CloudError> {
        if self.store.servers(self.team).await?.iter().any(|s| s.kind == kind) {
            return Err(CloudError::HasServers(kind.as_str()));
        }
        if !self.store.disconnect(self.team, kind).await? {
            return Err(CloudError::NotConnected(kind.as_str()));
        }
        Ok(())
    }

    /// Sets how the autoscaler treats `kind`'s account (decision 0025).
    pub async fn set_scaling(&self, kind: CloudKind, mode: ScalingMode) -> Result<(), CloudError> {
        if self.store.set_scaling(self.team, kind, mode).await? {
            Ok(())
        } else {
            Err(CloudError::NotConnected(kind.as_str()))
        }
    }

    /// Whether `kind` is connected: what to say first, before anything else a server would need.
    pub async fn connected(&self, kind: CloudKind) -> Result<(), CloudError> {
        let accounts = self.store.accounts(self.team).await?;
        if accounts.iter().any(|a| a.kind == kind) {
            Ok(())
        } else {
            Err(CloudError::NotConnected(kind.as_str()))
        }
    }

    pub(crate) async fn account(&self, kind: CloudKind) -> Result<(CloudAccount, String), CloudError> {
        let account = self.store.accounts(self.team).await?.into_iter().find(|a| a.kind == kind);
        let account = account.ok_or(CloudError::NotConnected(kind.as_str()))?;
        let token = self.token(&account)?;
        Ok((account, token))
    }

    fn token(&self, account: &CloudAccount) -> Result<String, CloudError> {
        let (sealed, kind) = (&account.sealed_token, account.kind);
        let token = self.sealer.open(sealed, &token_context(self.team, kind)).or_else(|error| {
            first_teams_old_context(self.team, kind).map_or(Err(error), |old| self.sealer.open(sealed, &old))
        });
        token.map_err(|_| CloudError::TokenDoesNotOpen)
    }

    /// Creates a server in `kind`'s account that installs Weft on its first boot, within the account's limit.
    pub async fn create_server(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        release: &Release<'_>,
    ) -> Result<(CloudServer, Machine), CloudError> {
        let (account, token) = self.account(kind).await?;
        let id =
            ServerId::parse(&self.ids.next("srv")).map_err(|e| CloudError::Unavailable(e.to_string()))?;
        let script = release.cloud_script_for(&id)?;
        let name = machine_name(&id);
        let new = NewMachine {
            name: &name,
            region: &account.region,
            size: kind.size(),
            user_data: &script,
            tag: CLOUD_TAG,
        };
        // Reserved before the provider is asked, with a compare-and-set against the limit the store holds, so a
        // person and the autoscaler (or two control planes) creating at once never pass it together
        // (`Autoscaler.tla`), nor pass a limit lowered as they reserve (`CloudLimit.tla`).
        let reserved = CloudServer {
            id,
            team: self.team.clone(),
            kind,
            machine: String::new(),
            region: account.region.clone(),
            created_at: self.clock.now(),
        };
        if !self.store.reserve(reserved.clone()).await? {
            return Err(CloudError::AtLimit { kind: kind.as_str(), limit: account.max_servers });
        }
        let machine = match provider.create(&token, &new).await {
            Ok(machine) => machine,
            // A lost answer may hide a machine that was made: the reservation stays, counting against the limit,
            // until `settle` finds the machine or finds there is none (`specs/tla/ServerLifecycle.tla`).
            Err(ProviderError::Unavailable(detail)) => {
                return Err(CloudError::Unanswered {
                    kind: kind.as_str(),
                    server: reserved.id.to_string(),
                    detail,
                });
            }
            Err(error) => {
                self.store.forget(self.team, &reserved.id).await?;
                return Err(refused(kind, error));
            }
        };
        let server = CloudServer { machine: machine.id.clone(), ..reserved };
        self.store.created(server.clone()).await?;
        Ok((server, machine))
    }

    /// Settles the reservations among `rows` whose provider answer never came, by listing the provider's machines:
    /// one whose machine is there becomes that server; one whose machine is not there is freed. Tagged machines
    /// with no reservation are left alone: another Weft may share the account. Says what it did, a line each.
    pub async fn settle(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        rows: &[CloudServer],
    ) -> Result<Vec<String>, CloudError> {
        let now = self.clock.now();
        // Only this team's: another team's reservation is not in this account, and would be freed as "not
        // found" while its machine runs in its own (`ServerLifecycle.tla`, `must-fail-crossteam`).
        let open: Vec<&CloudServer> =
            rows.iter().filter(|r| &r.team == self.team && r.kind == kind && unsettled(r, now)).collect();
        if open.is_empty() {
            return Ok(Vec::new());
        }
        let (_, token) = self.account(kind).await?;
        let machines = provider.list(&token, CLOUD_TAG).await?;
        let mut done = Vec::new();
        for row in open {
            let name = machine_name(&row.id);
            match machines.iter().find(|m| m.name == name) {
                Some(machine) => {
                    self.store.created(CloudServer { machine: machine.id.clone(), ..row.clone() }).await?;
                    done.push(format!(
                        "found {}: {} made it, though its answer was lost",
                        row.id,
                        kind.as_str()
                    ));
                }
                None => {
                    self.store.forget(self.team, &row.id).await?;
                    done.push(format!("freed {}'s place: {} never made it", row.id, kind.as_str()));
                }
            }
        }
        Ok(done)
    }

    /// The server Weft created as `id`, if it did.
    pub async fn server(&self, id: &str) -> Result<CloudServer, CloudError> {
        let servers = self.store.servers(self.team).await?;
        servers
            .into_iter()
            .find(|s| s.id.as_str() == id)
            .ok_or_else(|| CloudError::NoSuchServer(id.to_owned()))
    }

    /// Removes `server` from its account, and forgets it. One the provider has removed already counts as gone.
    pub async fn destroy_server(
        &self,
        provider: &impl ComputeProvider,
        server: &CloudServer,
    ) -> Result<(), CloudError> {
        if &server.team != self.team {
            return Err(CloudError::NoSuchServer(server.id.to_string()));
        }
        let (_, token) = self.account(server.kind).await?;
        match provider.destroy(&token, &server.machine).await {
            Ok(()) | Err(ProviderError::NotFound(_)) => {}
            Err(error) => return Err(refused(server.kind, error)),
        }
        self.store.forget(self.team, &server.id).await?;
        Ok(())
    }
}

/// What to do before disconnecting an account that holds the edge address: turn edge mode off, or wait until `until`.
fn holding(until: Option<&str>) -> String {
    match until {
        Some(at) => format!("it is given back at {at}, and the account can be disconnected then"),
        None => "turn edge mode off with `weft edge disable` first, and disconnect it once the address is given back, \
                 two minutes later"
            .to_owned(),
    }
}

/// Where a provider offers Weft's size: `it has fsn1, hel1 and nbg1`.
fn offered_in(regions: &[String]) -> String {
    match regions {
        [] => "it offers that size in no region just now".to_owned(),
        [one] => format!("it has {one}"),
        [rest @ .., last] => format!("it has {} and {last}", rest.join(", ")),
    }
}

/// A provider's refusal of the token, with what token to make in its place; any other error as the provider gave it.
/// The provider's words lose a full stop of their own, as the message puts one after them.
fn refused(kind: CloudKind, error: ProviderError) -> CloudError {
    match error {
        ProviderError::Refused(said) => {
            let said = said.trim_end().trim_end_matches('.').to_owned();
            CloudError::TokenRefused { kind: kind.as_str(), said, needs: kind.token_needs() }
        }
        other => CloudError::Provider(other),
    }
}

/// A limit as asked: a whole number of servers from 1 to the largest.
fn limit(asked: &str) -> Result<u32, CloudError> {
    let limit = asked.trim().parse::<u32>().ok().filter(|n| (1..=LARGEST_LIMIT).contains(n));
    limit.ok_or_else(|| CloudError::InvalidLimit(asked.trim().to_owned()))
}

/// What one server Weft makes in `kind` costs a month in `region`, or `None` when the provider does not say: the
/// account is kept all the same, its cost unknown until its limit next changes (decision 0073).
async fn priced(
    provider: &impl ComputeProvider,
    token: &str,
    region: &str,
    kind: CloudKind,
) -> Option<MonthlyPrice> {
    provider.monthly_price(token, region, kind.size()).await.ok()
}

/// What the store said of a limit, as the error a person reads.
fn set(kind: CloudKind, outcome: LimitSet) -> Result<(), CloudError> {
    match outcome {
        LimitSet::Set => Ok(()),
        LimitSet::NoAccount => Err(CloudError::NotConnected(kind.as_str())),
        LimitSet::BelowServers(running) => Err(CloudError::BelowServers { kind: kind.as_str(), running }),
    }
}

#[cfg(test)]
#[path = "clouds_tests.rs"]
mod tests;
