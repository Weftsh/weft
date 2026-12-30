//! Stripe lets go of a connection nothing was asked on for a while, and may do so just as the next call arrives:
//! nobody would know then whether what it asked was done.

use weft_testkit::closing::Closing;

use super::*;

const CHECKOUT: &str = "/v1/checkout/sessions";

fn at(stripe: &Closing) -> Api {
    Api::at(&stripe.url, "the-operators-key", "price_plan", &Trust::default())
}

#[test]
fn asks_on_no_connection_stripe_may_be_closing() {
    let stripe = Closing::after(1, "{}");
    let api = at(&stripe);
    api.call(Call::Get(&[]), "/v1/prices/price_plan", "price").expect("the price");
    api.call(Call::Post(&[("mode", "subscription")]), CHECKOUT, "price").expect("the checkout");
    assert_eq!(stripe.arrived(), ["GET /v1/prices/price_plan", "POST /v1/checkout/sessions"]);
}

/// A call that was lost may have been done: sent again by itself, it could charge a team twice.
#[test]
fn a_call_lost_on_the_way_is_not_sent_again() {
    let stripe = Closing::after(0, "{}");
    let lost = at(&stripe).call(Call::Post(&[("mode", "subscription")]), CHECKOUT, "price");
    assert!(matches!(lost, Err(BillingError::Unreachable(_))), "{lost:?}");
    assert_eq!(stripe.arrived(), ["POST /v1/checkout/sessions"]);
}
