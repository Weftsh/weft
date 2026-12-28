//! Turning a team's edge mode on (decision 0086). The provider makes the address and routes it to its first holder
//! before any of it is recorded, so a provider that will not route it (a token without the right to, a server in another
//! region) is an answer to the person who asked, and no name is ever pointed at an address that leads nowhere. The
//! provider bills the address from the moment it makes it, so what it is asked is kept first, and what becomes of it is
//! settled whatever happens in between (`crate::edge_asked`, `specs/tla/EdgeAsked.tla`).

use weft_domain::edge::turned_on;
use weft_domain::edge_asked::Giving;
use weft_domain::edge_chosen::{Weighed, choose};
use weft_domain::{CloudKind, EdgeAsked, EdgeRecord};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, ComputeProvider, EdgeStore, EdgeWritten, FloatingAddress,
    Ids, ProviderError, Sealer, ServerStore,
};

use crate::edge::{Edge, EdgeError, on_already};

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
    /// already; an address made for an edge that is refused is given back. Under the team's edge lock, so that no pass
    /// gives the address back as its edge is recorded.
    pub async fn enable(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
    ) -> Result<EdgeRecord, EdgeError> {
        // Read again under the lock, which one that is refused all the same need not wait for.
        if let Some(edge) = self.servers.edge(self.team).await? {
            return Err(on_already(&edge));
        }
        self.cloud().account(kind).await?;
        let held = self.servers.lock_edge(self.team).await?;
        let outcome = self.turn_on(provider, kind).await;
        self.servers.unlock_edge(held).await;
        outcome
    }

    async fn turn_on(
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
        // No server can have been told of an address that is not made yet.
        let fit = Weighed { fit: &sorted.out.fit, ..Weighed::default() };
        let (Some(holder), standby) = choose(None, None, fit) else {
            return Err(sorted.too_few(kind));
        };
        let refused = |error| EdgeError::Provider { kind: kind.as_str(), error };
        // Where the provider names no address, what it held before is all that tells one it made since.
        let before = if kind.names_addresses() {
            Vec::new()
        } else {
            provider.addresses(&token).await.map_err(refused)?.into_iter().map(|held| held.id).collect()
        };
        let (team, label) = (self.team.clone(), format!("weft-{}", self.ids.next("edge")));
        let mut asked = EdgeAsked::before_asking(team, kind, label, self.clock.now(), before);
        self.servers.ask_address(&asked).await?;
        let address = match provider.create_address(&token, region, &asked.label).await {
            Ok(address) => address,
            Err(error @ ProviderError::Unavailable(_)) => {
                return Err(EdgeError::NoAnswer { kind: kind.as_str(), next: asked.looked_for(), error });
            }
            Err(error) => {
                self.settled(&asked).await;
                return Err(refused(error));
            }
        };
        asked.made = Some((address.id.clone(), address.address));
        if let Err(error) = self.servers.ask_address(&asked).await {
            return Err(self.given_back(provider, &token, &asked, &address, error.into()).await);
        }
        let record = EdgeRecord {
            team: self.team.clone(),
            cloud: kind,
            address_id: address.id.clone(),
            address: address.address,
            region: Some(account.region.clone()),
            holder: Some(holder.clone()),
            standby: standby.clone(),
            routes: [holder.clone()].into(),
            read_at: None,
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
                EdgeWritten::Done(started) => Ok(*started),
                EdgeWritten::NotActive(server) => Err(EdgeError::Changed { server }),
                EdgeWritten::Stale => {
                    Err(self.servers.edge(self.team).await?.map_or(EdgeError::Busy, |edge| on_already(&edge)))
                }
            }
        }
        .await;
        let started = match started {
            Ok(started) => started,
            // The store may have recorded the edge and its answer been lost: the next pass reads whether it did.
            Err(why @ EdgeError::Unavailable(_)) => return Err(why),
            Err(why) => return Err(self.given_back(provider, &token, &asked, &address, why).await),
        };
        self.settled(&asked).await;
        let (what, why) = turned_on(started.address, &holder, standby.as_ref());
        self.log(what, why).await?;
        Ok(started)
    }

    /// Gives back `address`, made as was `asked` for an edge that did not come on, for `why`: the provider bills it while
    /// it is held. What to tell the person, which is where it still is when the provider does not take it back.
    async fn given_back(
        &self,
        provider: &impl ComputeProvider,
        token: &str,
        asked: &EdgeAsked,
        address: &FloatingAddress,
        why: EdgeError,
    ) -> EdgeError {
        // For the next look to tell, should the answer be lost. Where it cannot be kept the address goes back all the
        // same: whoever asked is told of it.
        let _ = self.servers.ask_address(&EdgeAsked { giving: Giving::Asked, ..asked.clone() }).await;
        match provider.delete_address(token, &address.id).await {
            Ok(()) | Err(ProviderError::NotFound(_)) => {
                self.settled(asked).await;
                why
            }
            Err(error) => {
                let (why, kind, address) = (Box::new(why), asked.cloud.as_str(), address.address);
                EdgeError::NotGivenBack { why, kind, address, error }
            }
        }
    }

    /// Forgets what was `asked`. What cannot be forgotten now is by the next look, which finds the edge that holds the
    /// address, or no address: an answer already sure is not made an error for it.
    async fn settled(&self, asked: &EdgeAsked) {
        let _ = self.servers.address_settled(asked).await;
    }
}
