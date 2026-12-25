//! Bringing the provider to a team's edge (decision 0086, `specs/tla/EdgeAddress.tla`): the address moved to its holder, and
//! the edge's record kept saying where visitors may arrive meanwhile (`EdgeRecord::routes`), so that a server the address
//! is still routed to has its part in the edge until it is not.

use weft_domain::CloudServer;
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, ComputeProvider, EdgeStore, Ids, ProviderError, Sealer,
    ServerStore, ServerStoreError,
};

use crate::edge::Edge;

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
    ) -> Result<(), ProviderError> {
        let Ok(held) = self.servers.lock_edge(self.team).await else {
            return Err(ProviderError::Unavailable("the edge lock cannot be taken right now".to_owned()));
        };
        let routed = self.route(provider, token, made).await;
        self.servers.unlock_edge(held).await;
        routed
    }

    /// The record says where the address may be routed, and that it was last read at no server, before the provider is
    /// asked to move it, and what the provider answers changes nothing in it: only a pass that reads the address at the
    /// holder does. A holder that changes in between is read again, as holders are chosen without the lock. While no
    /// server holds the address it is asked only where it is, and only until the record says so.
    async fn route(
        &self,
        provider: &impl ComputeProvider,
        token: &str,
        made: &[CloudServer],
    ) -> Result<(), ProviderError> {
        for _ in 0..3 {
            let edge = self.servers.edge(self.team).await.map_err(|error| unkept(&error))?;
            let Some(edge) = edge.filter(|edge| edge.on()) else { return Ok(()) };
            let holder = edge.holder.as_ref().and_then(|holder| made.iter().find(|m| &m.id == holder));
            let to = holder.and_then(|holder| holder.machine.as_ref());
            if to.is_none() && !edge.routes.is_empty() {
                return Ok(());
            }
            let routed_to = provider.address(token, &edge.address_id).await?.routed_to;
            let there = |m: &&CloudServer| {
                m.kind == edge.cloud && m.machine.as_ref().map(|id| id.as_str()) == routed_to.as_deref()
            };
            let at = made.iter().find(there).filter(|_| routed_to.is_some()).map(|m| &m.id);
            let routes = edge.routes_read(at);
            let to = to.filter(|to| routed_to.as_deref() != Some(to.as_str()));
            let read_at = at.filter(|at| to.is_none() && edge.holder.as_ref() == Some(*at));
            if to.is_none() && routes == edge.routes && read_at == edge.read_at.as_ref() {
                return Ok(());
            }
            if self.servers.edge_routes(&edge, &routes, read_at).await.map_err(|error| unkept(&error))? {
                let Some(machine) = to else { return Ok(()) };
                return provider.route_address(token, &edge.address_id, machine.as_str()).await;
            }
        }
        Err(ProviderError::Unavailable(
            "the edge changed each time it was read: the next pass asks".to_owned(),
        ))
    }
}
