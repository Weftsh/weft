//! Each team's billing kept in memory with its billing lock (`MemoryBilling`), decision 0087.

use std::collections::{BTreeMap, BTreeSet};
use std::future::poll_fn;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

use weft_domain::{TeamBilling, TeamId};
use weft_ports::{BillingStore, BillingStoreError, MOST_WAIT_FOR_BILLING, TellsOfBilling, Word};

use crate::stripe_events::Events;
use crate::{MemoryActivity, lock};

/// Each team's billing, by team, and who holds or waits for a team's billing lock.
#[derive(Debug, Default)]
pub struct MemoryBilling {
    billings: Mutex<BTreeMap<TeamId, TeamBilling>>,
    locks: Arc<Mutex<Locks>>,
    pub(crate) events: Mutex<Events>,
    /// The teams whose billing cannot be read (`MemoryBilling::fail`).
    unread: Mutex<BTreeSet<TeamId>>,
}

/// The teams whose billing lock is held, how many wait for each team's, and the tasks to wake as one is given back.
#[derive(Debug, Default)]
struct Locks {
    held: BTreeSet<TeamId>,
    waiting: BTreeMap<TeamId, usize>,
    wakers: Vec<Waker>,
}

/// One that waits for `team`'s billing lock, counted for as long as it does.
struct Waits<'a> {
    locks: &'a Mutex<Locks>,
    team: &'a TeamId,
}

impl Drop for Waits<'_> {
    fn drop(&mut self) {
        let mut locks = lock(self.locks);
        if let Some(waiting) = locks.waiting.get_mut(self.team) {
            *waiting = waiting.saturating_sub(1);
        }
    }
}

/// A team's billing lock while it is held: given back once it is dropped.
#[derive(Debug)]
pub struct HeldBilling {
    team: TeamId,
    locks: Arc<Mutex<Locks>>,
}

impl Drop for HeldBilling {
    fn drop(&mut self) {
        let waiting = {
            let mut locks = lock(&self.locks);
            locks.held.remove(&self.team);
            std::mem::take(&mut locks.wakers)
        };
        waiting.into_iter().for_each(Waker::wake);
    }
}

impl MemoryBilling {
    /// Makes every later read of `team`'s billing fail (`true`), or work again (`false`): `billing`, and `billings`,
    /// which holds it too.
    pub fn fail(&self, team: &TeamId, failing: bool) {
        let mut unread = lock(&self.unread);
        if failing {
            unread.insert(team.clone())
        } else {
            unread.remove(team)
        };
    }

    fn held(&self, team: &TeamId) -> HeldBilling {
        HeldBilling { team: team.clone(), locks: Arc::clone(&self.locks) }
    }

    /// `BillingStore::save_billing`; with `told`, told of in the same step (`specs/tla/StepTold.tla`): the word is written
    /// while the billings are held, and before this one is kept, so one that cannot be written leaves it.
    fn saved(
        &self,
        held: &HeldBilling,
        billing: &TeamBilling,
        told: Option<(&MemoryActivity, &Word)>,
    ) -> Result<(), BillingStoreError> {
        if held.team != billing.team {
            return Err(BillingStoreError::Unavailable("another team's billing lock is held".to_owned()));
        }
        let mut billings = lock(&self.billings);
        if let Some((activity, word)) = told {
            activity.say(word).map_err(BillingStoreError::Unavailable)?;
        }
        billings.insert(billing.team.clone(), billing.clone());
        Ok(())
    }
}

impl BillingStore for MemoryBilling {
    type BillingLock = HeldBilling;

    async fn billing(&self, team: &TeamId) -> Result<Option<TeamBilling>, BillingStoreError> {
        if lock(&self.unread).contains(team) {
            return Err(BillingStoreError::Unavailable("the fake billing was told to fail".to_owned()));
        }
        Ok(lock(&self.billings).get(team).cloned())
    }

    async fn billings(&self) -> Result<Vec<TeamBilling>, BillingStoreError> {
        if !lock(&self.unread).is_empty() {
            return Err(BillingStoreError::Unavailable("the fake billing was told to fail".to_owned()));
        }
        Ok(lock(&self.billings).values().filter(|b| b.subscription.is_some()).cloned().collect())
    }

    async fn billing_for_customer(&self, customer: &str) -> Result<Option<TeamBilling>, BillingStoreError> {
        Ok(lock(&self.billings).values().find(|b| b.customer.as_deref() == Some(customer)).cloned())
    }

    async fn save_billing(&self, held: &HeldBilling, billing: &TeamBilling) -> Result<(), BillingStoreError> {
        self.saved(held, billing, None)
    }

    async fn lock_billing(&self, team: &TeamId) -> Result<HeldBilling, BillingStoreError> {
        let _waits = {
            let mut locks = lock(&self.locks);
            if locks.held.insert(team.clone()) {
                return Ok(self.held(team));
            }
            let waiting = locks.waiting.entry(team.clone()).or_default();
            if *waiting >= MOST_WAIT_FOR_BILLING {
                return Err(BillingStoreError::Busy);
            }
            *waiting += 1;
            Waits { locks: &self.locks, team }
        };
        poll_fn(|cx| {
            let mut locks = lock(&self.locks);
            if locks.held.insert(team.clone()) {
                Poll::Ready(())
            } else {
                locks.wakers.push(cx.waker().clone());
                Poll::Pending
            }
        })
        .await;
        Ok(self.held(team))
    }

    async fn lock_billing_for_a_deploy(&self, team: &TeamId) -> Result<HeldBilling, BillingStoreError> {
        self.lock_billing(team).await
    }

    async fn unlock_billing(&self, held: HeldBilling) {
        drop(held);
    }
}

impl TellsOfBilling<MemoryActivity> for MemoryBilling {
    async fn save_billing_telling(
        &self,
        activity: &MemoryActivity,
        held: &HeldBilling,
        billing: &TeamBilling,
        word: &Word,
    ) -> Result<(), BillingStoreError> {
        self.saved(held, billing, Some((activity, word)))
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;

    use super::*;

    weft_testkit::billing_store_contract!((MemoryBilling::default(), ()));
    weft_testkit::tells_of_billing_contract!(((MemoryBilling::default(), MemoryActivity::default()), ()));

    #[test]
    fn a_second_holder_of_a_teams_billing_lock_waits_for_the_first() {
        let store = MemoryBilling::default();
        let team = TeamId::parse("team_a").unwrap();
        let first = weft_testkit::block_on(store.lock_billing(&team)).unwrap();
        let mut second = Box::pin(store.lock_billing(&team));
        let mut cx = std::task::Context::from_waker(Waker::noop());
        assert!(second.as_mut().poll(&mut cx).is_pending(), "held by the first");
        let other = weft_testkit::block_on(store.lock_billing(&TeamId::parse("team_b").unwrap())).unwrap();
        assert!(second.as_mut().poll(&mut cx).is_pending(), "another team's lock is its own");
        weft_testkit::block_on(store.unlock_billing(first));
        assert!(matches!(second.as_mut().poll(&mut cx), Poll::Ready(Ok(_))), "given back");
        weft_testkit::block_on(store.unlock_billing(other));
    }
}
