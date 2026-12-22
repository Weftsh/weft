//! Connecting a cloud account, for the first time or again with a new token (decisions 0021 and 0171). Weft reads "no
//! such server" from a provider as a server already gone, so a token of another account, or of another Hetzner
//! project, would have each server it is asked to remove, and the edge address, called gone while they go on being
//! billed where they stand. A new token takes the old one's place only once it sees what Weft made.

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;

use weft_domain::{CloudAccount, CloudKind, CloudServer, machine_name};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, ComputeProvider, Ids, ProviderError, Sealer, ServerStore,
    TellsOfEdges,
};

use crate::cloud_errors::CloudError;
use crate::clouds::{CLOUD_TAG, Clouds, refused};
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
    S: ServerStore + TellsOfEdges<A>,
    Cl: CloudStore,
    A: ActivityStore + AlertStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Connects `kind`'s account, or connects it again: refused where the token does not see the servers or the edge
    /// address Weft made with the one before it, unless the person says to leave them. Checked and kept under the
    /// team's edge lock, as disconnecting is, so that no address is taken with the old token in between. An address asked
    /// for that no edge holds (`crate::edge_asked`) is one Weft made, and one left is given back with the old token.
    pub async fn connect(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        asked: &AccountAsked<'_>,
    ) -> Result<CloudAccount, CloudError> {
        let unavailable = |error: weft_ports::ServerStoreError| CloudError::Unavailable(error.to_string());
        let held = self.servers.lock_edge(self.team).await.map_err(unavailable)?;
        let outcome = async {
            let edge = self.servers.edge(self.team).await.map_err(unavailable)?;
            let ours = self.asked_of(kind).await.map_err(|e| unread(&e))?;
            let edge = edge.filter(|edge| edge.cloud == kind).map(|edge| (edge.address_id, edge.address));
            let mut addresses: Vec<EdgeAddress> =
                ours.iter().filter_map(|asked| asked.made.clone()).collect();
            addresses.extend(edge);
            let old = self.token_of(kind).await;
            let account = self.cloud().connect_as(provider, kind, asked, &addresses).await?;
            if asked.leave_servers {
                self.let_go(provider, old, ours).await.map_err(|e| unread(&e))?;
            }
            Ok(account)
        }
        .await;
        self.servers.unlock_edge(held).await;
        outcome
    }
}

impl<S: CloudStore, X: Sealer + ?Sized, I: Ids + ?Sized, C: Clock + ?Sized> Clouds<'_, S, X, I, C> {
    /// Checks the token `asked` names with the provider: that it opens an account, and the one Weft's servers and
    /// `addresses` stand in. What it does not see is asked of the token it replaces: what neither sees is gone, and what the
    /// old one sees stands in another account. Where the old one answers no more, one thing seen says it is the same
    /// account.
    pub(crate) async fn check_token(
        &self,
        provider: &impl ComputeProvider,
        asked: &AccountAsked<'_>,
        kind: CloudKind,
        before: Option<&CloudAccount>,
        addresses: &[EdgeAddress],
    ) -> Result<(), CloudError> {
        let token = asked.token.trim();
        if asked.leave_servers {
            provider.list(token, CLOUD_TAG).await.map_err(|e| refused(kind, e))?;
            return Ok(());
        }
        let mut made = self.store.servers(self.team).await?;
        made.retain(|server| server.kind == kind);
        let mut unseen = unseen(provider, token, &made, addresses).await.map_err(|e| refused(kind, e))?;
        if unseen.is_empty() {
            return Ok(());
        }
        let some_seen = unseen.len() < made.len() + addresses.len();
        let gone = match before.and_then(|account| self.token(account).ok()) {
            Some(old) => self::unseen(provider, &old, &made, addresses).await.ok(),
            None => None,
        };
        match gone {
            Some(gone) => unseen.retain(|name| !gone.contains(name)),
            None if some_seen => unseen.clear(),
            None => {}
        }
        if unseen.is_empty() {
            return Ok(());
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
