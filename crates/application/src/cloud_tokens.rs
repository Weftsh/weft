//! Connecting a cloud account, for the first time or again with a new token (decisions 0021 and 0171). Weft reads "no
//! such server" from a provider as a server already gone, so a token of another account, or of another Hetzner
//! project, would have each server it is asked to remove, and the edge address, called gone while they go on being
//! billed where they stand. A new token takes the old one's place only once it sees what Weft made.

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;

use weft_domain::{CloudAccount, CloudKind, CloudServer, MonthlyPrice, ServerId, machine_name, settles_in};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, ComputeProvider, EdgeStore, Ids, ProviderError, Sealer,
    ServerStore,
};

use crate::cloud_errors::CloudError;
use crate::cloud_sizes::region_name;
use crate::clouds::{CLOUD_TAG, Clouds, limit, priced, refused};
use crate::edge::{Edge, unread};

/// An address the provider holds for the team's edge: its id for it, and the address.
pub(crate) type EdgeAddress = (String, IpAddr);

/// An account as a person asks to connect it.
#[derive(Clone, Copy)]
pub struct AccountAsked<'a> {
    pub region: &'a str,
    pub max_servers: &'a str,
    pub token: &'a str,
    /// As the provider names it; `None` keeps the size the account has, or takes the one Weft picks.
    pub size: Option<&'a str>,
    /// The person takes on what the token does not see of what Weft made: it is gone, or theirs to remove.
    pub leave_servers: bool,
}

impl std::fmt::Debug for AccountAsked<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountAsked").field("region", &self.region).finish_non_exhaustive()
    }
}

impl<S, Cl, A, X, I, C> Edge<'_, S, Cl, A, X, I, C>
where
    S: ServerStore + EdgeStore,
    Cl: CloudStore,
    A: ActivityStore + AlertStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Connects `kind`'s account, or connects it again: refused where the token does not see the servers or the edge
    /// address Weft made with the one before it, unless the person says to leave them. Checked and kept under the
    /// team's edge lock, as disconnecting is, so that no address is taken with the old token in between; what needs no
    /// lock is refused before it, so that an account asked for wrongly keeps nobody waiting. An address asked for that
    /// no edge holds (`crate::edge_asked`) is one Weft made, and one left is given back with the old token.
    pub async fn connect(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        asked: &AccountAsked<'_>,
    ) -> Result<CloudAccount, CloudError> {
        let unavailable = |error: weft_ports::ServerStoreError| CloudError::Unavailable(error.to_string());
        let offered = self.cloud().offered(provider, kind, asked).await?;
        let held = self.servers.lock_edge(self.team).await.map_err(unavailable)?;
        let outcome = async {
            let edge = self.servers.edge(self.team).await.map_err(unavailable)?;
            let ours = self.asked_of(kind).await.map_err(|e| unread(&e))?;
            let edge = edge.filter(|edge| edge.cloud == kind).map(|edge| (edge.address_id, edge.address));
            // None that is gone, or that was asked of an account left before this one.
            let ours: Vec<_> = ours.into_iter().filter(|asked| asked.giving.looks_on()).collect();
            if !asked.leave_servers {
                // As read beside the account as it is: connecting makes its time anew, and a leaving cut off before this
                // would then read as one that was done (the model's `Renew`).
                for asked in &ours {
                    self.servers.ask_address(asked).await.map_err(unavailable)?;
                }
            }
            let mut addresses: Vec<EdgeAddress> = ours.into_iter().filter_map(|asked| asked.made).collect();
            addresses.extend(edge);
            let cloud = self.cloud();
            let connected = cloud.connect_as(provider, kind, asked, offered, &addresses);
            if asked.leave_servers { self.leaving(provider, kind, connected).await } else { connected.await }
        }
        .await;
        self.servers.unlock_edge(held).await;
        outcome
    }
}

/// An account as it was asked for, once its provider said that it makes such servers there.
pub(crate) struct Offered {
    pub(crate) region: String,
    pub(crate) max_servers: u32,
    /// The size its servers are to have; `None` for the one Weft picks.
    pub(crate) size: Option<String>,
    /// The size the account had as this was read, which is kept where none was asked.
    pub(crate) kept: Option<String>,
    pub(crate) price: Option<MonthlyPrice>,
}

impl<S: CloudStore, X: Sealer + ?Sized, I: Ids + ?Sized, C: Clock + ?Sized> Clouds<'_, S, X, I, C> {
    /// Reads what was `asked`, and with its token whether the provider makes servers of that size in that region, and
    /// for how much: an account is never kept in a region whose every server the provider would refuse (decision 0171).
    pub(crate) async fn offered(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        asked: &AccountAsked<'_>,
    ) -> Result<Offered, CloudError> {
        let token = asked.token.trim();
        let region = region_name(asked.region)?;
        let max_servers = limit(asked.max_servers)?;
        let picked = asked.size.map(weft_domain::asked_size).transpose().map_err(CloudError::InvalidSize)?;
        let before = self.store.accounts(self.team).await?.into_iter().find(|a| a.kind == kind);
        let kept = before.and_then(|account| account.size);
        let size = picked.flatten().or_else(|| kept.clone());
        let chosen = size.as_deref().unwrap_or_else(|| kind.size()).to_owned();
        let offered = provider.regions(token, &chosen).await.map_err(|e| refused(kind, e))?;
        if !offered.contains(&region) {
            return Err(CloudError::NoSuchRegion { kind: kind.as_str(), region, size: chosen, offered });
        }
        let price = priced(provider, token, &region, &chosen).await;
        Ok(Offered { region, max_servers, size, kept, price })
    }

    /// Checks the token `asked` names with the provider: that it opens an account, and the one Weft's servers and
    /// `addresses` stand in. What it does not see is asked of the token it replaces: what neither sees is gone, and what the
    /// old one sees stands in another account. Where the old one answers no more, one thing seen says it is the same
    /// account. A server whose create lost its answer may yet be made in the old one's, so that neither shows it says
    /// nothing until the call can act no more (`specs/tla/ServerLifecycle.tla`, `ConnectChecks`). Answers the servers it
    /// checked, for the store to refuse the account where one was reserved since; none where they are left.
    pub(crate) async fn check_token(
        &self,
        provider: &impl ComputeProvider,
        asked: &AccountAsked<'_>,
        kind: CloudKind,
        before: Option<&CloudAccount>,
        addresses: &[EdgeAddress],
    ) -> Result<Option<Vec<ServerId>>, CloudError> {
        let token = asked.token.trim();
        if asked.leave_servers {
            provider.list(token, CLOUD_TAG).await.map_err(|e| refused(kind, e))?;
            return Ok(None);
        }
        let mut made = self.store.servers(self.team).await?;
        made.retain(|server| server.kind == kind);
        let checked: Vec<ServerId> = made.iter().map(|server| server.id.clone()).collect();
        // Before either account is asked: a list read by then may miss a machine made after it.
        let asked_at = self.clock.now();
        let mut unseen = unseen(provider, token, &made, addresses).await.map_err(|e| refused(kind, e))?;
        if unseen.is_empty() {
            return Ok(Some(checked));
        }
        let some_seen = unseen.len() < made.len() + addresses.len();
        let gone = match before.and_then(|account| self.token(account).ok()) {
            Some(old) => self::unseen(provider, &old, &made, addresses).await.ok(),
            None => None,
        };
        let mut to_come = None;
        match gone {
            Some(gone) => {
                to_come = made.iter().find(|server| {
                    let id = server.id.to_string();
                    let may_come = server.machine.is_none() && !settles_in(server, asked_at).is_zero();
                    may_come && unseen.contains(&id) && gone.contains(&id)
                });
                unseen.retain(|name| !gone.contains(name));
            }
            None if some_seen => unseen.clear(),
            None => {}
        }
        if unseen.is_empty() {
            return to_come.map_or(Ok(Some(checked)), |server| Err(self.not_said_yet(server)));
        }
        Err(CloudError::AnotherAccount { kind: kind.as_str(), unseen })
    }
}

/// What of `made` and `addresses` the account `token` opens does not hold, each as a person knows it.
async fn unseen(
    provider: &impl ComputeProvider,
    token: &str,
    made: &[CloudServer],
    addresses: &[EdgeAddress],
) -> Result<Vec<String>, ProviderError> {
    let machines = provider.list(token, CLOUD_TAG).await?;
    // A server whose create lost its answer has a name there and no machine's id here.
    let there = |server: &CloudServer| {
        machines.iter().any(|m| Some(&m.id) == server.machine.as_ref() || m.name == machine_name(&server.id))
    };
    let mut unseen: Vec<String> = made.iter().filter(|s| !there(s)).map(|s| s.id.to_string()).collect();
    for (id, address) in addresses {
        match provider.address(token, id).await {
            Ok(_) => {}
            Err(ProviderError::NotFound(_)) => unseen.push(format!("the edge address {address}")),
            Err(error) => return Err(error),
        }
    }
    Ok(unseen)
}
