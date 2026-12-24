//! Which of several endpoints counts, and what `specs/tla/StripeEndpoint.tla` says of a list that somebody else changes
//! between the read and the write. Each finding by itself, and its words, is `specs/features/billing.feature`.

use std::collections::BTreeSet;
use std::sync::Mutex;

use weft_adapter_fakes::FakeStripe;
use weft_testkit::billing_events::events;
use weft_testkit::block_on;

use super::*;

const OURS: &str = "https://weft.test/v1/webhooks/stripe";
const NEEDED: [&str; 2] = ["checkout.session.completed", "invoice.paid"];

/// What the release before needs, which still runs while a deploy puts this one beside it.
const NEEDED_BEFORE: [&str; 1] = ["checkout.session.completed"];

/// Stripe, where somebody does `meanwhile` once between a check's read and its write.
struct Crossed<'a, F> {
    stripe: &'a FakeStripe,
    meanwhile: Mutex<Option<F>>,
}

impl<F: FnOnce() + Send> BillingEvents for Crossed<'_, F> {
    async fn endpoints(&self) -> Result<Vec<BillingEndpoint>, BillingEventsError> {
        let read = self.stripe.endpoints().await;
        let meanwhile = self.meanwhile.lock().unwrap().take();
        meanwhile.expect("a check reads once")();
        read
    }

    async fn set_events(
        &self,
        id: &str,
        events: &BTreeSet<String>,
    ) -> Result<BillingEndpoint, BillingEventsError> {
        self.stripe.set_events(id, events).await
    }
}

fn check(stripe: &impl BillingEvents, needed: &[&str]) -> StripeEndpoint {
    block_on(StripeEndpoint::check(stripe, OURS, needed)).unwrap()
}

/// A check during which somebody does `meanwhile` between its read and its write.
fn check_crossed_by(stripe: &FakeStripe, needed: &[&str], meanwhile: impl FnOnce() + Send) -> StripeEndpoint {
    check(&Crossed { stripe, meanwhile: Mutex::new(Some(meanwhile)) }, needed)
}

fn added(names: &[&str]) -> StripeEndpoint {
    StripeEndpoint::Added(names.iter().map(|&name| name.to_owned()).collect())
}

/// Every event sent by the only endpoint there is.
fn sent(stripe: &FakeStripe) -> BTreeSet<String> {
    block_on(stripe.endpoints()).unwrap().remove(0).events
}

/// `OnlyWhatCrossed`: a write leaves out no event that was there when the list was read.
#[test]
fn what_is_written_is_all_that_was_read_and_what_is_missing() {
    let stripe = FakeStripe::default();
    let id = stripe.make_endpoint(OURS, true, &events(&["charge.failed", "invoice.paid"]));
    let person = || {
        block_on(stripe.set_events(&id, &events(&["payout.paid"]))).unwrap();
    };
    assert_eq!(check_crossed_by(&stripe, &NEEDED, person), added(&["checkout.session.completed"]));
    let written = events(&["charge.failed", "checkout.session.completed", "invoice.paid"]);
    assert_eq!(stripe.events_asked_for().last(), Some(&(id.clone(), written)));
}

/// `AllThereInTheEnd`, in a deploy: the older release writes back what it read before the newer one wrote.
#[test]
fn an_event_another_control_plane_wrote_over_is_back_after_a_later_check() {
    let stripe = FakeStripe::default();
    stripe.make_endpoint(OURS, true, &events(&["charge.failed"]));
    let newer = || assert_eq!(check(&stripe, &NEEDED), added(&NEEDED));
    assert_eq!(check_crossed_by(&stripe, &NEEDED_BEFORE, newer), added(&NEEDED_BEFORE));
    assert_eq!(sent(&stripe), events(&["charge.failed", "checkout.session.completed"]), "written over");
    assert_eq!(check(&stripe, &NEEDED), added(&["invoice.paid"]));
    assert_eq!(check(&stripe, &NEEDED_BEFORE), StripeEndpoint::SendsAll);
    assert_eq!(sent(&stripe), events(&["charge.failed", "checkout.session.completed", "invoice.paid"]));
}

/// `AllThereInTheEnd`, with a person in Stripe's Dashboard: whichever release's write crosses what they add.
#[test]
fn an_event_weft_needs_that_a_person_adds_meanwhile_is_there_after_a_later_check() {
    for needed in [&NEEDED[..], &NEEDED_BEFORE] {
        let stripe = FakeStripe::default();
        let id = stripe.make_endpoint(OURS, true, &events(&["charge.failed"]));
        let person = || {
            block_on(stripe.set_events(&id, &events(&["charge.failed", "invoice.paid"]))).unwrap();
        };
        assert_eq!(check_crossed_by(&stripe, needed, person), added(needed));
        check(&stripe, &NEEDED);
        let all = events(&["charge.failed", "checkout.session.completed", "invoice.paid"]);
        assert_eq!(sent(&stripe), all, "crossed by a release that needs {needed:?}");
    }
}

#[test]
fn the_enabled_endpoint_counts_beside_disabled_ones_and_ones_elsewhere() {
    let stripe = FakeStripe::default();
    let few = events(&["invoice.paid", "charge.failed"]);
    stripe.make_endpoint(OURS, false, &few);
    let ours = stripe.make_endpoint(OURS, true, &few);
    stripe.make_endpoint("https://shop.test/stripe", true, &few);
    assert_eq!(check(&stripe, &NEEDED), added(&["checkout.session.completed"]));
    let written = events(&["charge.failed", "checkout.session.completed", "invoice.paid"]);
    assert_eq!(stripe.events_asked_for(), [(ours, written)], "no other endpoint is written to");
}

/// Each endpoint here lacks an event, so that a check that took it for Weft's would write to it.
#[test]
fn nothing_is_written_where_no_one_endpoint_is_wefts() {
    let near =
        ["http://weft.test/v1/webhooks/stripe", "https://weft.test/v1/webhooks/stripe/", "https://weft.test"];
    let mut cases: Vec<_> = near.map(|url| (vec![(url, true)], StripeEndpoint::Missing)).into();
    cases.push((vec![(OURS, false)], StripeEndpoint::Disabled));
    cases.push((vec![(OURS, true), (OURS, true)], StripeEndpoint::Several(2)));
    for (endpoints, found) in cases {
        let stripe = FakeStripe::default();
        for (url, enabled) in &endpoints {
            stripe.make_endpoint(url, *enabled, &events(&["invoice.paid"]));
        }
        assert_eq!(check(&stripe, &NEEDED), found, "{endpoints:?}");
        assert_eq!(stripe.events_asked_for(), [], "{endpoints:?}");
    }
}
