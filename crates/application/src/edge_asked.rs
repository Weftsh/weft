//! The addresses asked of a provider for a team's edge and held by none (decision 0086, `specs/tla/EdgeAsked.tla`): made
//! while the answer was lost, or for an edge that did not come on and not taken back. Each is billed until it is given
//! back, so what was asked is kept from before the provider is asked, and looked at until none is left. That Weft gives
//! one back is kept before the provider is asked to take it, so that the team is told however much fails after it.

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;

use weft_domain::edge_asked::{Giving, Held};
use weft_domain::{Activity, CloudAccount, CloudKind, EdgeAsked};
use weft_ports::{
    ActivityStore, ActivityStoreError, AlertStore, Clock, CloudStore, ComputeProvider, EdgeStore, Ids,
    ProviderError, Sealer, ServerStore,
};

use crate::clouds::CloudError;
use crate::edge::{Edge, EdgeError, unread};

/// What a look at the provider found of an address asked for.
enum Found {
    /// Weft gave it back, just now or before: what was asked, with the address and that the provider has it no more.
    Given(EdgeAsked),
    /// The provider does not show it to this token, and Weft never asked it to take it back.
    Gone,
    /// Any of these may be it: the provider names none.
    Perhaps(Vec<IpAddr>),
    /// It holds it, or will not say: what it said, and what is now kept of what was asked.
    Still(String, EdgeAsked),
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
    /// What was asked of `kind` for this team and is not settled, as it is to be read beside the account connected there
    /// now (the model's `Read`). Where the store cannot say which that is, nothing is read.
    pub(crate) async fn asked_of(&self, kind: CloudKind) -> Result<Vec<EdgeAsked>, EdgeError> {
        let mut all = self.servers.addresses_asked().await?;
        all.retain(|asked| &asked.team == self.team && asked.cloud == kind);
        if all.iter().all(|asked| asked.giving != Giving::Left) {
            return Ok(all);
        }
        let accounts = self.cloud().store.accounts(self.team).await.map_err(CloudError::from)?;
        let account = accounts.iter().find(|account| account.kind == kind);
        Ok(all.into_iter().map(|asked| asked.read_beside(account)).collect())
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
        if let Some(told) = self.tell_kept(&asked).await? {
            self.servers.address_settled(&asked).await?;
            return Ok(Some(told));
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
        let account = self.cloud().account(asked.cloud).await;
        let elsewhere = account.as_ref().is_ok_and(|(account, _)| asked.maybe_elsewhere(account));
        let token = account.map(|(_, token)| token);
        let said = match self.look_for(provider, token, &asked, false).await? {
            Found::Still(..) if asked.told || !asked.overdue(now) => return Ok(None),
            Found::Still(said, kept) => {
                let entry = self.alert(asked.still_there(&said, true)).await?;
                self.servers.ask_address(&EdgeAsked { told: true, ..kept }).await?;
                return Ok(Some(entry));
            }
            Found::Gone if elsewhere => Some(self.alert(asked.elsewhere(&[])).await?),
            Found::Gone => None,
            Found::Given(given) => self.tell_given(&given).await?,
            Found::Perhaps(addresses) if elsewhere => Some(self.alert(asked.elsewhere(&addresses)).await?),
            Found::Perhaps(addresses) => Some(self.alert(asked.perhaps(&addresses)).await?),
        };
        self.servers.address_settled(&asked).await?;
        Ok(said)
    }

    /// Tells of an address that the provider is not asked about any more, from what was kept of it.
    async fn tell_kept(&self, asked: &EdgeAsked) -> Result<Option<Activity>, EdgeError> {
        match (asked.giving, &asked.made) {
            (Giving::No | Giving::Asked, _) => Ok(None),
            (Giving::Given, Some((_, address))) => {
                let (what, why) = asked.given_back(*address);
                self.log(what, why).await.map(Some)
            }
            (Giving::Given | Giving::Left, _) => {
                self.alert(asked.still_there(&"no answer that Weft kept", false)).await.map(Some)
            }
        }
    }

    /// Tells that the address was `given` back. That the provider answered is kept first, for the next look to tell should
    /// this one not; where it cannot be, what was kept before the provider was asked still says that it was.
    async fn tell_given(&self, given: &EdgeAsked) -> Result<Option<Activity>, EdgeError> {
        let _ = self.servers.ask_address(given).await;
        self.tell_kept(given).await
    }

    /// Looks for the address `asked` for with `token`, and gives back each that is it, once it is kept that Weft does.
    /// Of an account being left (`leaving`) more than that was kept before it was.
    async fn look_for(
        &self,
        provider: &impl ComputeProvider,
        token: Result<String, CloudError>,
        asked: &EdgeAsked,
        leaving: bool,
    ) -> Result<Found, EdgeError> {
        let token = match token {
            Ok(token) => token,
            Err(error) => return Ok(Found::Still(error.to_string(), asked.clone())),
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
                Err(error) => return Ok(Found::Still(error.to_string(), asked.clone())),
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
            return Ok(Found::Perhaps(perhaps));
        }
        let mut found = Found::Gone;
        for (id, address) in there {
            let made = Some((id.clone(), address));
            let asking = EdgeAsked { made, giving: Giving::Asked, ..asked.clone() };
            if !leaving && asking != *asked {
                self.servers.ask_address(&asking).await?;
            }
            match provider.delete_address(&token, &id).await {
                Ok(()) => found = Found::Given(EdgeAsked { giving: Giving::Given, ..asking }),
                // Asked before, by a call whose answer or whose entry was lost.
                Err(ProviderError::NotFound(_)) if asked.giving == Giving::Asked => {
                    found = Found::Given(EdgeAsked { giving: Giving::Given, ..asking });
                }
                Err(ProviderError::NotFound(_)) => {}
                Err(error) => return Ok(Found::Still(error.to_string(), asking)),
            }
        }
        Ok(found)
    }

    /// Runs `leave`, which takes `kind`'s account from Weft or puts another in its place, and gives back what was asked
    /// of it with the token it had. That it is left is kept first: a look after it would ask another account, to which
    /// the address is not there. Under the team's edge lock (the model's `Leave`).
    pub(crate) async fn leaving<T>(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        leave: impl Future<Output = Result<T, CloudError>>,
    ) -> Result<T, CloudError> {
        let all = self.asked_of(kind).await.map_err(|e| unread(&e))?;
        let account = self.cloud().account(kind).await;
        let connected = |account: &Result<(CloudAccount, String), CloudError>| {
            account.as_ref().map(|(account, _)| account.created_at).map_err(Clone::clone)
        };
        let left = async {
            for asked in all.iter().filter(|asked| asked.giving.looks_on()) {
                // From now on: the account may have been connected again since the address was asked for.
                let left = EdgeAsked { giving: Giving::Left, at: self.clock.now(), ..asked.clone() };
                self.servers.ask_address(&left).await.map_err(|e| unread(&e.into()))?;
            }
            leave.await
        }
        .await;
        match left {
            Ok(done) => {
                self.let_go(provider, account, all).await.map_err(|e| unread(&e))?;
                Ok(done)
            }
            Err(error) => {
                // Still the same account: as it was. What cannot be kept so is read so all the same (`asked_of`).
                if connected(&self.cloud().account(kind).await) == connected(&account) {
                    for asked in &all {
                        let _ = self.servers.ask_address(asked).await;
                    }
                }
                Err(error)
            }
        }
    }

    /// Gives back what was asked of an `account` that Weft now holds another token for, or none, with the token it held:
    /// its last chance to, so an address it cannot be sure of is said, with where to look for it. One that the team's
    /// edge holds is its own, and only forgotten here, as `settle` does. What could not be written is kept, and said by
    /// the next look, and keeps none of the others from being given back (the model's `LastLook`).
    async fn let_go(
        &self,
        provider: &impl ComputeProvider,
        account: Result<(CloudAccount, String), CloudError>,
        all: Vec<EdgeAsked>,
    ) -> Result<(), EdgeError> {
        let edge = self.servers.edge(self.team).await?;
        let mut outcome = Ok(());
        for asked in all {
            let told = if asked.held_by(edge.as_ref()) {
                Ok(())
            } else {
                self.tell_last(provider, account.clone(), &asked).await
            };
            let settled = match told {
                Ok(()) => self.servers.address_settled(&asked).await.map_err(EdgeError::from),
                Err(error) => Err(error),
            };
            outcome = outcome.and(settled);
        }
        outcome
    }

    /// The last look at the address `asked` for, with the token of the `account` that was left, and what it found said.
    async fn tell_last(
        &self,
        provider: &impl ComputeProvider,
        account: Result<(CloudAccount, String), CloudError>,
        asked: &EdgeAsked,
    ) -> Result<(), EdgeError> {
        // Of an account left before this one, whose token this is not.
        if self.tell_kept(asked).await?.is_none() {
            let settled = asked.settles_in(self.clock.now()).is_zero();
            let elsewhere = account.as_ref().is_ok_and(|(account, _)| asked.maybe_elsewhere(account));
            let token = account.map(|(_, token)| token);
            match self.look_for(provider, token, asked, true).await? {
                Found::Given(given) => {
                    self.tell_given(&given).await?;
                }
                Found::Gone if elsewhere => {
                    self.alert(asked.elsewhere(&[])).await?;
                }
                Found::Gone if settled || asked.made.is_some() => {}
                Found::Gone => {
                    self.alert(asked.still_there(&"no such address yet", false)).await?;
                }
                Found::Perhaps(addresses) if elsewhere => {
                    self.alert(asked.elsewhere(&addresses)).await?;
                }
                Found::Perhaps(addresses) => {
                    self.alert(asked.perhaps(&addresses)).await?;
                }
                Found::Still(said, _) => {
                    self.alert(asked.still_there(&said, false)).await?;
                }
            }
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
