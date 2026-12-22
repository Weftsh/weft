//! The addresses asked of a provider for a team's edge and held by none (decision 0086, `specs/tla/EdgeAsked.tla`): made
//! while the answer was lost, or for an edge that did not come on and not taken back. Each is billed until it is given
//! back, so what was asked is kept from before the provider is asked, and looked at until none is left.

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;

use weft_domain::edge_asked::Held;
use weft_domain::{Activity, CloudKind, EdgeAsked};
use weft_ports::{
    ActivityStore, ActivityStoreError, AlertStore, Clock, CloudStore, ComputeProvider, EdgeStore, Ids,
    ProviderError, Sealer, ServerStore,
};

use crate::clouds::CloudError;
use crate::edge::{Edge, EdgeError};

/// What a look at the provider found of an address asked for.
enum Found {
    /// The provider does not hold it: this one was given back just now, or it had none.
    Gone(Option<IpAddr>),
    /// Any of these may be it: the provider names none.
    Perhaps(Vec<IpAddr>),
    /// It holds it, or will not say, and this is what it said.
    Still(String),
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
    /// What was asked of `kind` for this team and is not settled.
    pub(crate) async fn asked_of(&self, kind: CloudKind) -> Result<Vec<EdgeAsked>, EdgeError> {
        let mut all = self.servers.addresses_asked().await?;
        all.retain(|asked| &asked.team == self.team && asked.cloud == kind);
        Ok(all)
    }

    /// One look at the address `asked` for, under the team's edge lock (the model's `Pass`): forgotten where an edge
    /// holds it, given back where none does, and said, once, where the provider will not take it back or Weft cannot
    /// tell which it is. What it wrote in the activity log.
    pub async fn settle(
        &self,
        provider: &impl ComputeProvider,
        asked: &EdgeAsked,
    ) -> Result<Option<Activity>, EdgeError> {
        let held = self.servers.lock_edge(self.team).await?;
        let outcome = async {
            // As it stands now: whoever asked held the lock until it had written what became of it.
            let all = self.asked_of(asked.cloud).await?;
            match all.into_iter().find(|kept| kept.label == asked.label) {
                Some(asked) => self.settle_held(provider, asked).await,
                None => Ok(None),
            }
        }
        .await;
        self.servers.unlock_edge(held).await;
        outcome
    }

    async fn settle_held(
        &self,
        provider: &impl ComputeProvider,
        asked: EdgeAsked,
    ) -> Result<Option<Activity>, EdgeError> {
        let edge = self.servers.edge(self.team).await?;
        if asked.held_by(edge.as_ref()) {
            self.servers.address_settled(&asked).await?;
            return Ok(None);
        }
        // The edge's own address may be on no server for now, and is never the one that may be left over.
        let asked = match edge.filter(|edge| edge.cloud == asked.cloud) {
            Some(edge) => EdgeAsked { before: [asked.before, vec![edge.address_id]].concat(), ..asked },
            None => asked,
        };
        let now = self.clock.now();
        if !asked.settles_in(now).is_zero() {
            return Ok(None);
        }
        let said = match self.look_for(provider, self.token_of(asked.cloud).await, &asked).await {
            Found::Still(_) if asked.told || !asked.overdue(now) => return Ok(None),
            Found::Still(said) => {
                let entry = self.alert(asked.still_there(&said, true)).await?;
                self.servers.ask_address(&EdgeAsked { told: true, ..asked }).await?;
                return Ok(Some(entry));
            }
            Found::Gone(None) => None,
            Found::Gone(Some(address)) => {
                let (what, why) = asked.given_back(address);
                Some(self.log(what, why).await?)
            }
            Found::Perhaps(addresses) => Some(self.alert(asked.perhaps(&addresses)).await?),
        };
        self.servers.address_settled(&asked).await?;
        Ok(said)
    }

    pub(crate) async fn token_of(&self, kind: CloudKind) -> Result<String, CloudError> {
        self.cloud().account(kind).await.map(|(_, token)| token)
    }

    /// Looks for the address `asked` for with `token`, and gives back each that is it.
    async fn look_for(
        &self,
        provider: &impl ComputeProvider,
        token: Result<String, CloudError>,
        asked: &EdgeAsked,
    ) -> Found {
        let token = match token {
            Ok(token) => token,
            Err(error) => return Found::Still(error.to_string()),
        };
        let mut there: Vec<(String, IpAddr)> = asked.made.iter().cloned().collect();
        let mut perhaps = Vec::new();
        // A list is read a page at a time, and one read as another address is removed can miss one between two pages: only
        // one that two lists miss was never made.
        for _ in 0..2 {
            if !there.is_empty() || !perhaps.is_empty() {
                break;
            }
            let listed = match provider.addresses(&token).await {
                Ok(listed) => listed,
                Err(error) => return Found::Still(error.to_string()),
            };
            for address in listed {
                match asked.is(&address.id, address.label.as_deref(), address.routed_to.is_some()) {
                    Held::ThatOne => there.push((address.id, address.address)),
                    Held::Perhaps => perhaps.push(address.address),
                    Held::Another => {}
                }
            }
        }
        if !perhaps.is_empty() {
            return Found::Perhaps(perhaps);
        }
        let mut given = None;
        for (id, address) in there {
            match provider.delete_address(&token, &id).await {
                Ok(()) => given = Some(address),
                Err(ProviderError::NotFound(_)) => {}
                Err(error) => return Found::Still(error.to_string()),
            }
        }
        Found::Gone(given)
    }

    /// Gives back what was asked of an account that Weft now holds another token for, or none, with the `token` it held:
    /// its last chance to, so an address it cannot be sure of is said, with where to look for it. One that the team's
    /// edge holds is its own, and only forgotten here, as `settle` does. What could not be written is kept, and said by
    /// the next look. Under the team's edge lock (the model's `Leave`).
    pub(crate) async fn let_go(
        &self,
        provider: &impl ComputeProvider,
        token: Result<String, CloudError>,
        all: Vec<EdgeAsked>,
    ) -> Result<(), EdgeError> {
        let edge = self.servers.edge(self.team).await?;
        for asked in all {
            if asked.held_by(edge.as_ref()) {
                self.servers.address_settled(&asked).await?;
                continue;
            }
            let settled = asked.settles_in(self.clock.now()).is_zero();
            match self.look_for(provider, token.clone(), &asked).await {
                Found::Gone(Some(address)) => {
                    let (what, why) = asked.given_back(address);
                    self.log(what, why).await?;
                }
                Found::Gone(None) if settled || asked.made.is_some() => {}
                Found::Gone(None) => {
                    self.alert(asked.still_there(&"no such address yet", false)).await?;
                }
                Found::Perhaps(addresses) => {
                    self.alert(asked.perhaps(&addresses)).await?;
                }
                Found::Still(said) => {
                    self.alert(asked.still_there(&said, false)).await?;
                }
            }
            self.servers.address_settled(&asked).await?;
        }
        Ok(())
    }

    /// `words` in the activity log, and mailed to whoever has the team's alerts.
    async fn alert(&self, (what, why): (String, String)) -> Result<Activity, EdgeError> {
        let entry = Activity { done: false, ..self.entry(what, why) };
        self.activity.record_alert(entry.clone()).await.map_err(ActivityStoreError::from)?;
        Ok(entry)
    }
}
