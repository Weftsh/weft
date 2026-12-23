//! Stripe's events kept in memory until they are handled (decision 0087), beside each team's billing.

use std::collections::BTreeMap;
use std::time::Duration;

use weft_domain::Timestamp;
use weft_domain::billing::STRIPE_EVENT_KEPT;
use weft_ports::{BillingStoreError, StripeEvent, StripeEventStore, TakenEvent};

use crate::{MemoryBilling, lock};

/// An event, and how its handling stands.
#[derive(Debug, Clone)]
struct Kept {
    event: StripeEvent,
    due: Timestamp,
    tries: u32,
    lease_until: Timestamp,
    handled_at: Option<Timestamp>,
}

/// Every event kept, by Stripe's id, and whether a test has the store fail.
#[derive(Debug, Default)]
pub(crate) struct Events {
    kept: BTreeMap<String, Kept>,
    refusing: bool,
}

impl MemoryBilling {
    /// Keeping an event fails from now on, as in a database that is down, or no longer does.
    pub fn refuse_events(&self, refusing: bool) {
        lock(&self.events).refusing = refusing;
    }

    /// The ids of the events kept and not handled yet.
    pub fn events_waiting(&self) -> Vec<String> {
        let events = lock(&self.events);
        events.kept.values().filter(|k| k.handled_at.is_none()).map(|k| k.event.id.clone()).collect()
    }
}

impl StripeEventStore for MemoryBilling {
    async fn keep_event(&self, event: &StripeEvent, now: Timestamp) -> Result<bool, BillingStoreError> {
        let mut events = lock(&self.events);
        if events.refusing {
            return Err(BillingStoreError::Unavailable("a test has it fail".to_owned()));
        }
        if events.kept.contains_key(&event.id) {
            return Ok(false);
        }
        let never = Timestamp::from_millis(0);
        let kept = Kept { event: event.clone(), due: now, tries: 0, lease_until: never, handled_at: None };
        events.kept.insert(event.id.clone(), kept);
        Ok(true)
    }

    async fn take_event(
        &self,
        now: Timestamp,
        lease: Duration,
    ) -> Result<Option<TakenEvent>, BillingStoreError> {
        let mut events = lock(&self.events);
        let waiting: Vec<&Kept> = events.kept.values().filter(|k| k.handled_at.is_none()).collect();
        let out = |about: &StripeEvent| {
            waiting.iter().any(|k| {
                k.lease_until > now && (k.event.about, &k.event.object) == (about.about, &about.object)
            })
        };
        let next = waiting
            .iter()
            .filter(|k| k.due <= now && !out(&k.event))
            .min_by_key(|k| (k.due, &k.event.id))
            .map(|k| k.event.id.clone());
        let Some(kept) = next.and_then(|id| events.kept.get_mut(&id)) else { return Ok(None) };
        kept.tries += 1;
        kept.lease_until = now.plus(lease);
        Ok(Some(TakenEvent { event: kept.event.clone(), tries: kept.tries }))
    }

    async fn settle_event(&self, id: &str, now: Timestamp) -> Result<(), BillingStoreError> {
        let mut events = lock(&self.events);
        if let Some(kept) = events.kept.get_mut(id) {
            kept.handled_at.get_or_insert(now);
        }
        let forgotten = now.minus(STRIPE_EVENT_KEPT);
        events.kept.retain(|_, kept| kept.handled_at.is_none_or(|at| at >= forgotten));
        Ok(())
    }

    async fn put_off_event(&self, taken: &TakenEvent, due: Timestamp) -> Result<(), BillingStoreError> {
        let mut events = lock(&self.events);
        let kept = events.kept.get_mut(&taken.event.id);
        if let Some(kept) = kept.filter(|k| k.tries == taken.tries && k.handled_at.is_none()) {
            kept.due = due;
            kept.lease_until = Timestamp::from_millis(0);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::stripe_event_store_contract!((MemoryBilling::default(), ()));
}
