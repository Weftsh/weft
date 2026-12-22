//! Turning a team's edge mode on (decision 0086). The provider makes the address and routes it to its first holder
//! before any of it is recorded, so a provider that will not route it (a token without the right to, a server in another
//! region) is an answer to the person who asked, and no name is ever pointed at an address that leads nowhere.

use weft_domain::edge::{choose, turned_on};
use weft_domain::{CloudKind, EdgeRecord, TeamId};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, ComputeProvider, EdgeStore, EdgeWritten, Ids, Sealer,
    ServerStore,
};

use crate::edge::{Edge, EdgeError, on_already};

/// What a provider is told an address is for, where it names them.
fn label(team: &TeamId) -> String {
    format!("weft-edge-{team}")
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
    /// Turns edge mode on in `kind`'s account: an address from the provider, routed to the server there with the most
    /// room that may hold it (the holder), with a standby from the next fit server, when one exists. Refused when no
    /// server in the account can hold it, when the provider does not route it there, and while the team has an edge
    /// already; an address made for an edge that is refused is given back.
    pub async fn enable(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
    ) -> Result<EdgeRecord, EdgeError> {
        if let Some(edge) = self.servers.edge(self.team).await? {
            return Err(on_already(&edge));
        }
        let (account, token) = self.cloud().account(kind).await?;
        let region = account.region.as_str();
        let sorted = self.sorted(kind, Some(region), None).await?;
        let (Some(holder), standby) = choose(None, None, &sorted.fit) else {
            return Err(sorted.too_few(kind));
        };
        let refused = |error| EdgeError::Provider { kind: kind.as_str(), error };
        let address = provider.create_address(&token, region, &label(self.team)).await.map_err(refused)?;
        let record = EdgeRecord {
            team: self.team.clone(),
            cloud: kind,
            address_id: address.id.clone(),
            address: address.address,
            region: Some(account.region.clone()),
            holder: Some(holder.clone()),
            standby: standby.clone(),
            revision: 0,
            since: self.clock.now(),
            ending: None,
            names_left: None,
        };
        let started = async {
            let row = sorted.made.iter().find(|m| m.id == holder);
            let machine = row.and_then(|m| m.machine.as_ref()).ok_or(EdgeError::Busy)?;
            provider.route_address(&token, &address.id, machine.as_str()).await.map_err(refused)?;
            match self.servers.start_edge(&record).await? {
                EdgeWritten::Done(started) => Ok(started),
                EdgeWritten::NotActive(server) => Err(EdgeError::Changed { server }),
                EdgeWritten::Stale => {
                    Err(self.servers.edge(self.team).await?.map_or(EdgeError::Busy, |edge| on_already(&edge)))
                }
            }
        }
        .await;
        let started = match started {
            Ok(started) => started,
            Err(why) => {
                // Not kept, so given back: the provider bills an address while it is held.
                let _ = provider.delete_address(&token, &address.id).await;
                return Err(why);
            }
        };
        let (what, why) = turned_on(started.address, &holder, standby.as_ref());
        self.log(what, why).await?;
        Ok(started)
    }
}
