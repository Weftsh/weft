//! Bringing the provider to a team's edge (decision 0086, `specs/tla/EdgeAddress.tla`): the address moved to its holder, and
//! the edge's record kept saying where visitors may arrive meanwhile (`EdgeRecord::routes`), so that a server the address
//! is still routed to has its part in the edge until it is not.

use weft_domain::{CloudKind, CloudServer, EdgeRecord};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, ComputeProvider, EdgeStore, Ids, ProviderError, Sealer,
    ServerStore, ServerStoreError,
};

use crate::clouds::CloudError;
use crate::edge::{Edge, EdgeError};

/// What a look at where the provider routes a team's edge address came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Routed {
    /// Whether the record now answers another server than before for where the address rests (`EdgeRecord::rests_at`).
    pub changed: bool,
    pub went: Went,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Went {
    /// The address is at the holder, or no server is to have it.
    Settled,
    /// It is not at the holder, and nothing was asked for.
    Away,
    /// It was not at the holder, and the provider answered this when it was asked to move it there.
    Asked(Result<(), ProviderError>),
}

/// What one more read of a team's edge address came to (`Edge::read_again`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadAgain {
    /// Whether the team's routing tables now say another server of the address than before, so that the team is to be told.
    pub changed: bool,
    /// Whether the address has yet to reach the holder.
    pub away: bool,
}

/// Nothing is asked of a provider while the edge's record cannot be read or written.
fn unkept(error: &ServerStoreError) -> ProviderError {
    ProviderError::Unavailable(format!("it was not asked, as the edge cannot be read or written: {error}"))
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
    /// Under the team's edge lock, reads the holder and where the provider routes the address, and asks for a move where
    /// the two differ (the model's `Reconcile`), `made` being the servers Weft made for the team. Nothing while the edge
    /// is off.
    pub(crate) async fn reconcile(
        &self,
        provider: &impl ComputeProvider,
        token: &str,
        made: &[CloudServer],
    ) -> Result<Routed, ProviderError> {
        let Ok(held) = self.servers.lock_edge(self.team).await else {
            return Err(ProviderError::Unavailable("the edge lock cannot be taken right now".to_owned()));
        };
        let routed = self.route(provider, token, made, true).await;
        self.servers.unlock_edge(held).await;
        routed
    }

    /// The record says where the address may be routed, and that it was last read at no server, before the provider is
    /// asked to move it, and what the provider answers changes nothing in it: only a pass that reads the address at the
    /// holder does. A holder that changes in between is read again, as holders are chosen without the lock. While no
    /// server holds the address it is asked only where it is, and only until the record says so. No move is asked for
    /// unless `asks`, for which the team's edge lock is held.
    async fn route(
        &self,
        provider: &impl ComputeProvider,
        token: &str,
        made: &[CloudServer],
        asks: bool,
    ) -> Result<Routed, ProviderError> {
        let nothing = Routed { changed: false, went: Went::Settled };
        for _ in 0..3 {
            let edge = self.servers.edge(self.team).await.map_err(|error| unkept(&error))?;
            let Some(edge) = edge.filter(|edge| edge.on()) else { return Ok(nothing) };
            let holder = edge.holder.as_ref().and_then(|holder| made.iter().find(|m| &m.id == holder));
            let to = holder.and_then(|holder| holder.machine.as_ref());
            if to.is_none() && (!asks || !edge.routes.is_empty()) {
                return Ok(nothing);
            }
            let routed_to = provider.address(token, &edge.address_id).await?.routed_to;
            let there = |m: &&CloudServer| {
                m.kind == edge.cloud && m.machine.as_ref().map(|id| id.as_str()) == routed_to.as_deref()
            };
            let at = made.iter().find(there).filter(|_| routed_to.is_some()).map(|m| &m.id);
            let routes = edge.routes_read(at);
            let to = to.filter(|to| routed_to.as_deref() != Some(to.as_str()));
            let read_at = at.filter(|at| to.is_none() && edge.holder.as_ref() == Some(*at));
            let to = to.map(|to| asks.then_some(to));
            let as_it_was = routes == edge.routes && read_at == edge.read_at.as_ref();
            // Before a move is asked for the record is written as it stands too: that says that the holder is still the one read.
            let written = (as_it_was && !matches!(to, Some(Some(_))))
                || self.servers.edge_routes(&edge, &routes, read_at).await.map_err(|error| unkept(&error))?;
            if !written {
                continue;
            }
            let went = match to {
                None => Went::Settled,
                Some(None) => Went::Away,
                Some(Some(to)) => {
                    Went::Asked(provider.route_address(token, &edge.address_id, to.as_str()).await)
                }
            };
            let now = EdgeRecord { routes, read_at: read_at.cloned(), ..edge.clone() };
            return Ok(Routed { changed: now.rests_at() != edge.rests_at(), went });
        }
        Err(ProviderError::Unavailable(
            "the edge changed each time it was read: the next pass asks".to_owned(),
        ))
    }

    /// Reads once more where `provider`, which `cloud`'s account is with, routes the address after it said yes to a move,
    /// and keeps what it read; it asks for no move. The provider may take half a minute to answer, and the team's edge lock
    /// is a connection to the database, so it is not taken: what was read is kept only while the edge's record is as it was
    /// before (the model's `ReadAgain` and `KeepAgain`).
    pub async fn read_again(
        &self,
        provider: &impl ComputeProvider,
        cloud: CloudKind,
    ) -> Result<ReadAgain, EdgeError> {
        let edge = self.servers.edge(self.team).await?;
        if edge.is_none_or(|edge| !edge.on() || edge.cloud != cloud) {
            return Ok(ReadAgain { changed: false, away: false });
        }
        let (_, token) = self.cloud().account(cloud).await?;
        let made = self.clouds.servers(self.team).await.map_err(CloudError::from)?;
        let read = self.route(provider, &token, &made, false).await;
        let read = read.map_err(|error| EdgeError::Provider { kind: cloud.as_str(), error })?;
        Ok(ReadAgain { changed: read.changed, away: read.went != Went::Settled })
    }
}
