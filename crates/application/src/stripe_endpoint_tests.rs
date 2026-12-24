//! Which of several endpoints counts. Each finding by itself, and its words, is `specs/features/billing.feature`.

use super::*;

const OURS: &str = "https://weft.test/v1/webhooks/stripe";

fn endpoint(url: &str, enabled: bool, events: &[&str]) -> BillingEndpoint {
    let events = events.iter().map(|&event| event.to_owned()).collect();
    BillingEndpoint { id: format!("we_{url}"), url: url.to_owned(), enabled, events }
}

fn found(endpoints: &[BillingEndpoint]) -> StripeEndpoint {
    StripeEndpoint::among(endpoints, OURS, &["checkout.session.completed", "invoice.paid"])
}

#[test]
fn the_enabled_endpoint_counts_beside_disabled_ones_and_ones_elsewhere() {
    let beside = [
        endpoint(OURS, false, &["*"]),
        endpoint(OURS, true, &["invoice.paid", "charge.failed"]),
        endpoint("https://shop.test/stripe", true, &["*"]),
    ];
    assert_eq!(found(&beside), StripeEndpoint::Lacks(vec!["checkout.session.completed".to_owned()]));
}

#[test]
fn only_exactly_wefts_address_is_wefts() {
    let near =
        ["http://weft.test/v1/webhooks/stripe", "https://weft.test/v1/webhooks/stripe/", "https://weft.test"];
    for url in near {
        assert_eq!(found(&[endpoint(url, true, &["*"])]), StripeEndpoint::Missing, "{url}");
    }
}
