//! `FakeStripe` against the `BillingProvider` contract, and what only a test makes it do.

use weft_testkit::billing_provider::StripeHost;

use super::*;

impl StripeHost for FakeStripe {
    fn plan_price(&self) -> String {
        PLAN_PRICE.to_owned()
    }
    fn pay(&self, session: &str) {
        FakeStripe::pay(self, session);
    }
    fn set_status(&self, subscription: &str, status: &str) {
        FakeStripe::set_status(self, subscription, status);
    }
    fn expire(&self, session: &str) {
        FakeStripe::expire(self, session);
    }
    fn delete_customer(&self, customer: &str) {
        FakeStripe::delete_customer(self, customer);
    }
}

weft_testkit::billing_provider_contract!((FakeStripe::default(), ()));

#[test]
fn a_session_is_paid_once_at_most() {
    let stripe = FakeStripe::default();
    let team = TeamId::parse("team_a").unwrap();
    let asked = NewCheckout {
        team: team.clone(),
        price: PLAN_PRICE.to_owned(),
        quantity: 1,
        customer: None,
        promo_code: None,
        success_url: "https://weft.test/team".to_owned(),
        cancel_url: "https://weft.test/team".to_owned(),
    };
    let session = weft_testkit::block_on(stripe.start_checkout(&asked)).unwrap();
    stripe.pay(&session.id);
    stripe.pay(&session.id);
    assert_eq!(stripe.subscriptions_for(&team).len(), 1);
    assert_eq!(stripe.sessions_for(&team).len(), 1);
}

/// Stripe keeps a key for a day: the same call after that is a new one.
#[test]
fn a_key_that_is_forgotten_credits_a_second_time() {
    let stripe = FakeStripe::default();
    weft_testkit::block_on(async {
        let customer = stripe.make_customer(&TeamId::parse("team_a").unwrap(), None).await.unwrap();
        let first = stripe.credit_balance(&customer, 500, "ref_1", "Weft referral").await.unwrap();
        stripe.forget_keys();
        let second = stripe.credit_balance(&customer, 500, "ref_1", "Weft referral").await.unwrap();
        assert_ne!(first, second);
        let listed: Vec<_> = stripe.credits(&customer).await.unwrap().into_iter().map(|c| c.id).collect();
        assert_eq!(listed, [second, first], "both, newest first, as Stripe lists them");
        assert_eq!(stripe.credited().len(), 2);
    });
}
