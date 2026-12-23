//! The `BillingEvents` contract: `weft_testkit::billing_events_contract!(make())`, where the provider can also make a
//! webhook endpoint (`EndpointsHost`), as the operator does in Stripe's dashboard.

use std::collections::BTreeSet;

use weft_ports::{BillingEndpoint, BillingEvents, BillingEventsError, EVERY_EVENT};

/// Stripe's endpoints as a test drives them.
pub trait EndpointsHost: BillingEvents {
    /// The operator makes an endpoint at `url` that sends `events`: its id.
    fn make_endpoint(&self, url: &str, enabled: bool, events: &BTreeSet<String>) -> String;
}

/// Events by name, as an endpoint has them.
pub fn events(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

/// An endpoint made at Stripe, as it is to be listed.
fn made(host: &impl EndpointsHost, path: &str, enabled: bool, names: &[&str]) -> BillingEndpoint {
    let (url, events) = (format!("https://example.com/weft-contract/{path}"), events(names));
    BillingEndpoint { id: host.make_endpoint(&url, enabled, &events), url, enabled, events }
}

/// The endpoint by `id` as it is listed, once: the account may have others.
async fn listed(host: &impl EndpointsHost, id: &str) -> BillingEndpoint {
    let mut found = host.endpoints().await.unwrap();
    found.retain(|endpoint| endpoint.id == id);
    assert_eq!(found.len(), 1, "{id} is listed once");
    found.remove(0)
}

pub async fn lists_an_endpoint_as_it_is(host: &impl EndpointsHost) {
    let on = made(host, "on", true, &["invoice.paid", "customer.subscription.updated"]);
    let off = made(host, "off", false, &[EVERY_EVENT]);
    assert_eq!(listed(host, &on.id).await, on);
    assert_eq!(listed(host, &off.id).await, off);
}

pub async fn sets_exactly_the_events_given_and_nothing_else(host: &impl EndpointsHost) {
    let other = made(host, "other", true, &["invoice.paid"]);
    for enabled in [true, false] {
        let before = made(host, "set", enabled, &["invoice.paid", "charge.refunded"]);
        for names in [&["invoice.paid", "checkout.session.completed"][..], &[EVERY_EVENT], &["invoice.paid"]]
        {
            let after = BillingEndpoint { events: events(names), ..before.clone() };
            assert_eq!(host.set_events(&before.id, &after.events).await.unwrap(), after);
            assert_eq!(listed(host, &before.id).await, after, "the list given is the whole list");
        }
    }
    assert_eq!(listed(host, &other.id).await, other, "another endpoint stays as it was");
}

pub async fn refuses_to_set_no_events_at_all(host: &impl EndpointsHost) {
    let before = made(host, "none", true, &["invoice.paid"]);
    let said = host.set_events(&before.id, &BTreeSet::new()).await;
    assert!(matches!(said, Err(BillingEventsError::Refused(_))), "{said:?}");
    assert_eq!(listed(host, &before.id).await, before);
}

pub async fn finds_no_endpoint_by_an_id_it_never_gave(host: &impl EndpointsHost) {
    let said = host.set_events("we_none", &events(&["invoice.paid"])).await;
    assert!(matches!(said, Err(BillingEventsError::NotFound(_))), "{said:?}");
}

#[macro_export]
macro_rules! billing_events_contract {
    (async $make:expr, $run:path) => {
        $crate::billing_events_contract!(@cases async $make, $run);
    };
    ($make:expr) => {
        $crate::billing_events_contract!(@cases sync $make);
    };
    (@cases $($how:tt)+) => {
        mod billing_events_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(billing_events; $($how)+;
                lists_an_endpoint_as_it_is, sets_exactly_the_events_given_and_nothing_else,
                refuses_to_set_no_events_at_all, finds_no_endpoint_by_an_id_it_never_gave);
        }
    };
}
