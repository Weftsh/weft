//! The `StripeEventStore` contract: `weft_testkit::stripe_event_store_contract!((store, guard))`. That many control
//! planes asking at once are each given another event is the Postgres adapter's own test.

use std::time::Duration;

use weft_domain::Timestamp;
use weft_domain::billing::{STRIPE_EVENT_KEPT, StripeObject};
use weft_ports::{StripeEvent, StripeEventStore, TakenEvent};

const LEASE: Duration = Duration::from_secs(60);

fn at(seconds: u64) -> Timestamp {
    Timestamp::from_millis(1_000_000_000 + seconds * 1_000)
}

/// Stripe's word `id` of a change to the subscription `object`.
pub fn updated(id: &str, object: &str) -> StripeEvent {
    StripeEvent {
        id: id.to_owned(),
        kind: "customer.subscription.updated".to_owned(),
        about: StripeObject::Subscription,
        object: object.to_owned(),
        subscription: None,
        customer: None,
        amount_paid: 0,
    }
}

async fn taken(store: &impl StripeEventStore, seconds: u64) -> Option<(String, u32)> {
    let taken = store.take_event(at(seconds), LEASE).await.unwrap();
    taken.map(|taken| (taken.event.id, taken.tries))
}

fn named(id: &str, tries: u32) -> Option<(String, u32)> {
    Some((id.to_owned(), tries))
}

pub async fn hands_an_event_out_as_it_was_kept(store: &impl StripeEventStore) {
    let invoice = StripeEvent {
        id: "evt_1".to_owned(),
        kind: "invoice.paid".to_owned(),
        about: StripeObject::Invoice,
        object: "in_1".to_owned(),
        subscription: Some("sub_1".to_owned()),
        customer: Some("cus_1".to_owned()),
        amount_paid: 500,
    };
    assert_eq!(store.take_event(at(0), LEASE).await.unwrap(), None);
    assert!(store.keep_event(&invoice, at(0)).await.unwrap());
    let taken = store.take_event(at(0), LEASE).await.unwrap();
    assert_eq!(taken, Some(TakenEvent { event: invoice, tries: 1 }));
}

pub async fn keeps_an_event_delivered_again_once_also_when_it_was_handled(store: &impl StripeEventStore) {
    let event = updated("evt_1", "sub_1");
    assert!(store.keep_event(&event, at(0)).await.unwrap());
    assert!(!store.keep_event(&event, at(1)).await.unwrap(), "not handled yet");
    assert_eq!(taken(store, 2).await, named("evt_1", 1));
    assert!(!store.keep_event(&event, at(3)).await.unwrap(), "being handled");
    store.settle_event("evt_1", at(4)).await.unwrap();
    assert!(!store.keep_event(&event, at(5)).await.unwrap(), "handled");
    assert_eq!(taken(store, 1_000).await, None, "handled once");
}

pub async fn holds_an_event_for_its_lease_and_hands_it_out_again_after(store: &impl StripeEventStore) {
    store.keep_event(&updated("evt_1", "sub_1"), at(0)).await.unwrap();
    assert_eq!(taken(store, 0).await, named("evt_1", 1));
    assert_eq!(taken(store, 59).await, None, "still another's");
    assert_eq!(taken(store, 60).await, named("evt_1", 2), "whoever had it stopped");
}

pub async fn hands_an_event_put_off_out_once_it_is_due(store: &impl StripeEventStore) {
    store.keep_event(&updated("evt_1", "sub_1"), at(0)).await.unwrap();
    let first = store.take_event(at(0), LEASE).await.unwrap().unwrap();
    store.put_off_event(&first, at(10)).await.unwrap();
    assert_eq!(taken(store, 9).await, None);
    assert_eq!(taken(store, 10).await, named("evt_1", 2));
    store.put_off_event(&first, at(11)).await.unwrap();
    assert_eq!(taken(store, 12).await, None, "one that lost its lease gives nobody else's back");
    store.settle_event("evt_1", at(13)).await.unwrap();
    store.put_off_event(&TakenEvent { tries: 2, ..first }, at(14)).await.unwrap();
    assert_eq!(taken(store, 1_000).await, None, "handled is handled");
}

pub async fn hands_out_the_longest_due_and_one_event_of_an_object_at_a_time(store: &impl StripeEventStore) {
    for (id, object, seconds) in [("evt_b", "sub_1", 0), ("evt_a", "sub_1", 1), ("evt_c", "sub_2", 2)] {
        store.keep_event(&updated(id, object), at(seconds)).await.unwrap();
    }
    let first = store.take_event(at(3), LEASE).await.unwrap().unwrap();
    assert_eq!(first.event.id, "evt_b");
    assert_eq!(taken(store, 3).await, named("evt_c", 1), "another subscription's does not wait");
    assert_eq!(taken(store, 3).await, None, "the first subscription's other one does");
    store.put_off_event(&first, at(100)).await.unwrap();
    assert_eq!(taken(store, 4).await, named("evt_a", 1), "but not for as long as the first is put off");
}

pub async fn forgets_a_handled_event_only_once_stripe_sends_it_no_more(store: &impl StripeEventStore) {
    let kept = STRIPE_EVENT_KEPT.as_secs();
    let (old, waits, new) =
        (updated("evt_old", "sub_1"), updated("evt_waits", "sub_2"), updated("evt_new", "sub_3"));
    for event in [&old, &waits, &new] {
        store.keep_event(event, at(0)).await.unwrap();
    }
    store.settle_event("evt_old", at(0)).await.unwrap();
    store.settle_event("evt_new", at(kept)).await.unwrap();
    assert!(!store.keep_event(&old, at(kept)).await.unwrap(), "known for as long as it may come again");
    store.settle_event("evt_new", at(kept + 1)).await.unwrap();
    assert!(!store.keep_event(&waits, at(kept + 1)).await.unwrap(), "one not handled is never forgotten");
    assert!(!store.keep_event(&new, at(kept + 1)).await.unwrap());
    assert!(store.keep_event(&old, at(kept + 1)).await.unwrap(), "forgotten");
}

#[macro_export]
macro_rules! stripe_event_store_contract {
    (async $make:expr, $run:path) => {
        mod stripe_event_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(stripe_event_store; async $make, $run;
                hands_an_event_out_as_it_was_kept,
                keeps_an_event_delivered_again_once_also_when_it_was_handled,
                holds_an_event_for_its_lease_and_hands_it_out_again_after,
                hands_an_event_put_off_out_once_it_is_due,
                hands_out_the_longest_due_and_one_event_of_an_object_at_a_time,
                forgets_a_handled_event_only_once_stripe_sends_it_no_more);
        }
    };
    ($make:expr) => {
        mod stripe_event_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(stripe_event_store; sync $make;
                hands_an_event_out_as_it_was_kept,
                keeps_an_event_delivered_again_once_also_when_it_was_handled,
                holds_an_event_for_its_lease_and_hands_it_out_again_after,
                hands_an_event_put_off_out_once_it_is_due,
                hands_out_the_longest_due_and_one_event_of_an_object_at_a_time,
                forgets_a_handled_event_only_once_stripe_sends_it_no_more);
        }
    };
}
