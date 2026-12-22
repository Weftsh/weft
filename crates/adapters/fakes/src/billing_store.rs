//! Each team's billing kept in memory with its billing lock (`MemoryBilling`), decision 0087.

use std::collections::{BTreeMap, BTreeSet};
use std::future::poll_fn;
use std::sync::Mutex;
use std::task::{Poll, Waker};

use weft_domain::{TeamBilling, TeamId};
use weft_ports::{BillingStore, BillingStoreError, TellsOfPlans, Word};

use crate::{MemoryActivity, lock};

/// Each team's billing, by team, and the teams whose billing lock is held, with the tasks waiting for one.
#[derive(Debug, Default)]
pub struct MemoryBilling {
    billings: Mutex<BTreeMap<TeamId, TeamBilling>>,
    held: Mutex<(BTreeSet<TeamId>, Vec<Waker>)>,
}

/// A team's billing lock while it is held.
#[derive(Debug)]
pub struct HeldBilling(TeamId);

impl MemoryBilling {
    /// Keeps `billing`, with `word` where the team is told of it.
    fn keep(
        &self,
        held: &HeldBilling,
        billing: &TeamBilling,
        word: Option<(&MemoryActivity, &Word)>,
    ) -> Result<(), BillingStoreError> {
        if held.0 != billing.team {
            return Err(BillingStoreError::Unavailable("another team's billing lock is held".to_owned()));
        }
        let mut billings = lock(&self.billings);
        if let Some((activity, word)) = word {
            activity.say(word).map_err(BillingStoreError::Unavailable)?;
        }
        billings.insert(billing.team.clone(), billing.clone());
        Ok(())
    }
}

impl TellsOfPlans<MemoryActivity> for MemoryBilling {
    async fn move_plan(
        &self,
        activity: &MemoryActivity,
        held: &HeldBilling,
        billing: &TeamBilling,
        word: &Word,
    ) -> Result<(), BillingStoreError> {
        self.keep(held, billing, Some((activity, word)))
    }
}

impl BillingStore for MemoryBilling {
    type BillingLock = HeldBilling;

    async fn billing(&self, team: &TeamId) -> Result<Option<TeamBilling>, BillingStoreError> {
        Ok(lock(&self.billings).get(team).cloned())
    }

    async fn billings(&self) -> Result<Vec<TeamBilling>, BillingStoreError> {
        Ok(lock(&self.billings).values().filter(|b| b.subscription.is_some()).cloned().collect())
    }

    async fn billing_for_customer(&self, customer: &str) -> Result<Option<TeamBilling>, BillingStoreError> {
        Ok(lock(&self.billings).values().find(|b| b.customer.as_deref() == Some(customer)).cloned())
    }

    async fn save_billing(&self, held: &HeldBilling, billing: &TeamBilling) -> Result<(), BillingStoreError> {
        self.keep(held, billing, None)
    }

    async fn lock_billing(&self, team: &TeamId) -> Result<HeldBilling, BillingStoreError> {
        poll_fn(|cx| {
            let mut held = lock(&self.held);
            if held.0.insert(team.clone()) {
                Poll::Ready(())
            } else {
                held.1.push(cx.waker().clone());
                Poll::Pending
            }
        })
        .await;
        Ok(HeldBilling(team.clone()))
    }

    async fn unlock_billing(&self, held: HeldBilling) {
        let waiting = {
            let mut locks = lock(&self.held);
            locks.0.remove(&held.0);
            std::mem::take(&mut locks.1)
        };
        waiting.into_iter().for_each(Waker::wake);
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;

    use super::*;

    weft_testkit::billing_store_contract!(((MemoryBilling::default(), MemoryActivity::default()), ()));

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
