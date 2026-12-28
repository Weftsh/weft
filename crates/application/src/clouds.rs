//! Cloud accounts and the servers Weft creates in them (decision 0021). A server is created with the install
//! script as its cloud-init, so it installs Weft on its first boot with no SSH, and its agent dials out as an
//! SSH-installed one does. The account's token is checked when it is connected and kept sealed.

use weft_domain::{
    CloudAccount, CloudKind, CloudServer, LARGEST_LIMIT, MonthlyPrice, ScalingMode, ServerCap, ServerId,
    ServerRecord, TeamId, kept_unlisted, machine_name, settles_in, team_do_tag, unsettled,
};
use weft_ports::{
    Clock, CloudStore, ComputeProvider, Disconnected, Ids, LimitSet, Machine, NewMachine, ProviderError,
    Reserved, Sealer,
};

use crate::cloud_tokens::{AccountAsked, EdgeAddress, Offered};
use crate::server_install::Release;

pub use crate::cloud_errors::CloudError;
pub use weft_domain::CLOUD_TAG;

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
    /// Connects `kind` as `Edge::connect` does for a team with no edge address.
    #[cfg(test)]
    pub(crate) async fn connect(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        region: &str,
        max_servers: &str,
        token: &str,
    ) -> Result<CloudAccount, CloudError> {
        let asked = AccountAsked { region, max_servers, token, size: None, leave_servers: false };
        let offered = self.offered(provider, kind, &asked).await?;
        self.connect_as(provider, kind, &asked, offered, &[]).await
    }

    /// Connects `kind` as `asked`, which the provider `offered`, its token checked against the servers Weft made there
    /// and the edge's `addresses` held there before it is kept sealed. `Edge::connect` reads them and calls this under
    /// its lock.
    pub(crate) async fn connect_as(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        asked: &AccountAsked<'_>,
        offered: Offered,
        addresses: &[EdgeAddress],
    ) -> Result<CloudAccount, CloudError> {
        // Connecting again (a new token, a new limit) keeps how the account is scaled, and its size unless
        // another is asked.
        let before = self.store.accounts(self.team).await?.into_iter().find(|a| a.kind == kind);
        let checked = self.check_token(provider, asked, kind, before.as_ref(), addresses).await?;
        // Asked again where another size was picked while this waited for the lock.
        let same = offered.kept == before.as_ref().and_then(|a| a.size.clone());
        let offered = if same { offered } else { self.offered(provider, kind, asked).await? };
        let account = CloudAccount {
            team: self.team.clone(),
            kind,
            region: offered.region,
            max_servers: offered.max_servers,
            scaling: before.map(|a| a.scaling).unwrap_or_default(),
            sealed_token: self.sealer.seal(asked.token.trim(), &token_context(self.team, kind)),
            created_at: self.clock.now(),
            price: offered.price,
            size: offered.size,
        };
        let kept = match checked {
            Some(checked) => self.store.connect_checked(account.clone(), &checked).await?,
            None => self.store.connect(account.clone()).await?,
        };
        set(kind, kept)?;
        Ok(account)
    }

    /// Sets `kind`'s limit without its token (decision 0073), never below the servers Weft keeps there, and reads
    /// what a server costs again, of the size and in the region the account has as it is read: the account as it now
    /// stands.
    pub async fn set_limit(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        max_servers: &str,
    ) -> Result<CloudAccount, CloudError> {
        let max_servers = limit(max_servers)?;
        let account = self.kept(kind).await?;
        // A token that does not open reads no price: the limit is set all the same, its cost unknown.
        let price = match self.token(&account) {
            Ok(token) => priced(provider, &token, &account.region, account.size()).await,
            Err(_) => None,
        };
        set(kind, self.store.set_limit(&account, max_servers, price).await?)?;
        self.kept(kind).await
    }

    /// `kind`'s account, as the store has it.
    async fn kept(&self, kind: CloudKind) -> Result<CloudAccount, CloudError> {
        let account = self.store.accounts(self.team).await?.into_iter().find(|a| a.kind == kind);
        account.ok_or(CloudError::NotConnected(kind.as_str()))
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

    /// Forgets `kind`'s account, once Weft runs no servers in it: the store weighs them as it forgets, so one being made
    /// at the same moment is never left there with no token to remove it (`CloudLimit.tla`).
    pub async fn disconnect(&self, kind: CloudKind) -> Result<(), CloudError> {
        match self.store.disconnect(self.team, kind).await? {
            Disconnected::Done => Ok(()),
            Disconnected::HasServers => Err(CloudError::HasServers(kind.as_str())),
            Disconnected::NoAccount => Err(CloudError::NotConnected(kind.as_str())),
        }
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
        self.kept(kind).await.map(drop)
    }

    pub async fn account(&self, kind: CloudKind) -> Result<(CloudAccount, String), CloudError> {
        let account = self.kept(kind).await?;
        let token = self.token(&account)?;
        Ok((account, token))
    }

    pub(crate) fn token(&self, account: &CloudAccount) -> Result<String, CloudError> {
        let (sealed, kind) = (&account.sealed_token, account.kind);
        let token = self.sealer.open(sealed, &token_context(self.team, kind)).or_else(|error| {
            first_teams_old_context(self.team, kind).map_or(Err(error), |old| self.sealer.open(sealed, &old))
        });
        token.map_err(|_| CloudError::TokenDoesNotOpen)
    }

    /// Creates a server in `kind`'s account that installs Weft on its first boot, within the account's limit and what
    /// the team is held to without a plan (`cap`, from `Billing::may_add_server`).
    pub async fn create_server(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        release: &Release<'_>,
        cap: Option<ServerCap>,
    ) -> Result<(CloudServer, Machine), CloudError> {
        let (account, token) = self.account(kind).await?;
        let id =
            ServerId::parse(&self.ids.next("srv")).map_err(|e| CloudError::Unavailable(e.to_string()))?;
        let script = release.cloud_script_for(&id)?;
        let name = machine_name(&id);
        let team_tag = team_do_tag(self.team);
        let extra = [team_tag.as_str()];
        let new = NewMachine {
            name: &name,
            region: &account.region,
            size: account.size(),
            user_data: &script,
            tag: CLOUD_TAG,
            // DigitalOcean attaches these beside `tag`; other providers ignore them. Discovery still uses CLOUD_TAG.
            extra_tags: &extra,
        };
        // Reserved before the provider is asked, with a compare-and-set against the limit the store holds, so a
        // person and the autoscaler (or two control planes) creating at once never pass it together
        // (`Autoscaler.tla`), nor pass a limit lowered as they reserve (`CloudLimit.tla`), nor the team's cap. And
        // against the account as it was read: a machine made with the token of one replaced since would be billed there
        // with nobody told (`ServerLifecycle.tla`, `must-fail-stale`).
        let reserved = CloudServer {
            id,
            team: self.team.clone(),
            kind,
            machine: None,
            region: account.region.clone(),
            created_at: self.clock.now(),
            size: Some(account.size().to_owned()),
            price: account.price.clone(),
        };
        match self.store.reserve(&account, reserved.clone(), cap).await? {
            Reserved::Kept => {}
            Reserved::Replaced => {
                return Err(CloudError::Unavailable(format!(
                    "{}'s account was connected anew or disconnected as a server was about to be made in it, so none \
                     was made: try again",
                    kind.as_str()
                )));
            }
            Reserved::AtLimit => {
                return Err(CloudError::AtLimit { kind: kind.as_str(), limit: account.max_servers });
            }
            Reserved::NeedsPlan(why) => return Err(why.into()),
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
                self.store.forget(self.team, &reserved.id).await?; // conditional-write-dropped: already freed, or never held; the create still failed
                return Err(refused(kind, error));
            }
        };
        let server = CloudServer { machine: Some(machine.id.clone()), ..reserved };
        self.store.created(server.clone()).await?;
        Ok((server, machine))
    }

    /// Settles the reservations among `rows` whose provider answer never came, by listing the provider's machines:
    /// one whose machine is there becomes that server; one whose machine is not there is freed, unless the team's
    /// `records`, every one of them, say that its agent called in and it is not retired since (`kept_unlisted`).
    /// Tagged machines with no reservation are left alone: another Weft may share the account. Says what it did, a
    /// line each.
    pub async fn settle(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        rows: &[CloudServer],
        records: &[ServerRecord],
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
        let named = |machines: &[Machine], row: &CloudServer| {
            machines.iter().find(|m| m.name == machine_name(&row.id)).cloned()
        };
        let mut machines = provider.list(&token, CLOUD_TAG).await?;
        // A list is read a page at a time, and one read as another machine is removed can miss a machine between two
        // pages: only one that two lists miss was never made.
        if open.iter().any(|row| named(&machines, row).is_none()) {
            machines.extend(provider.list(&token, CLOUD_TAG).await?);
        }
        let mut done = Vec::new();
        for row in open {
            let record = records.iter().find(|record| record.id == row.id);
            match named(&machines, row) {
                Some(machine) => {
                    self.store.created(CloudServer { machine: Some(machine.id), ..row.clone() }).await?;
                    done.push(format!(
                        "found {}: {} made it, though its answer was lost",
                        row.id,
                        kind.as_str()
                    ));
                }
                None if kept_unlisted(record, now) => {}
                None => {
                    self.store.forget(self.team, &row.id).await?; // conditional-write-dropped: already freed under another settle; still say what this look found
                    let why = if record.is_some() { "has it no more" } else { "never made it" };
                    done.push(format!("freed {}'s place: {} {why}", row.id, kind.as_str()));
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

    /// Why `server`, a reservation, is not removed, nor another account connected in its account's place: the provider may have made it, and may say so yet.
    pub(crate) fn not_said_yet(&self, server: &CloudServer) -> CloudError {
        let minutes = settles_in(server, self.clock.now()).as_secs().div_ceil(60).max(1);
        CloudError::NotSaidYet { kind: server.kind.as_str(), server: server.id.to_string(), minutes }
    }

    /// Removes `server` from its account, and forgets it, for a person: Weft's own look tells of it as it forgets it
    /// (`crate::clouds_told`).
    pub async fn destroy_server(
        &self,
        provider: &impl ComputeProvider,
        server: &CloudServer,
    ) -> Result<(), CloudError> {
        self.unmake(provider, server).await?;
        self.store.forget(self.team, &server.id).await?; // conditional-write-dropped: already forgotten; the machine is gone at the provider either way
        Ok(())
    }

    /// Has `server`'s machine destroyed by its provider, and leaves it for the caller to forget. One the provider has
    /// removed already counts as gone; one whose machine the provider has not named may be a machine, so it is refused
    /// here, and only settled.
    pub(crate) async fn unmake(
        &self,
        provider: &impl ComputeProvider,
        server: &CloudServer,
    ) -> Result<(), CloudError> {
        if &server.team != self.team {
            return Err(CloudError::NoSuchServer(server.id.to_string()));
        }
        let Some(machine) = &server.machine else {
            return Err(self.not_said_yet(server));
        };
        let (_, token) = self.account(server.kind).await?;
        match provider.destroy(&token, machine).await {
            Ok(()) | Err(ProviderError::NotFound(_)) => Ok(()),
            Err(error) => Err(refused(server.kind, error)),
        }
    }
}

/// A provider's refusal of the token, with what token to make in its place; any other error as the provider gave it.
/// The provider's words lose a full stop of their own, as the message puts one after them.
pub(crate) fn refused(kind: CloudKind, error: ProviderError) -> CloudError {
    match error {
        ProviderError::Refused(said) => {
            let said = said.trim_end().trim_end_matches('.').to_owned();
            CloudError::TokenRefused { kind: kind.as_str(), said, needs: kind.token_needs() }
        }
        other => CloudError::Provider(other),
    }
}

/// A limit as asked: a whole number of servers from 1 to the largest.
pub(crate) fn limit(asked: &str) -> Result<u32, CloudError> {
    let limit = asked.trim().parse::<u32>().ok().filter(|n| (1..=LARGEST_LIMIT).contains(n));
    limit.ok_or_else(|| CloudError::InvalidLimit(asked.trim().to_owned()))
}

/// What one server Weft makes in `kind` costs a month in `region`, or `None` when the provider does not say: the
/// account is kept all the same, its cost unknown until its limit next changes (decision 0073).
pub(crate) async fn priced(
    provider: &impl ComputeProvider,
    token: &str,
    region: &str,
    size: &str,
) -> Option<MonthlyPrice> {
    provider.monthly_price(token, region, size).await.ok()
}

/// What the store said of a limit, as the error a person reads.
fn set(kind: CloudKind, outcome: LimitSet) -> Result<(), CloudError> {
    match outcome {
        LimitSet::Set => Ok(()),
        LimitSet::NoAccount => Err(CloudError::NotConnected(kind.as_str())),
        LimitSet::BelowServers(running) => Err(CloudError::BelowServers { kind: kind.as_str(), running }),
        LimitSet::ServerSince => Err(CloudError::Unavailable(format!(
            "Weft began to make a server in {}'s account as the new token was checked, so the account is as it was: \
             try again",
            kind.as_str()
        ))),
    }
}

#[cfg(test)]
#[path = "clouds_tests.rs"]
mod tests;
