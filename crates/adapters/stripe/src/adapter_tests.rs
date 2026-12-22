//! Stand-alone checks of the Stripe adapter against the in-process stand-in (`tests.rs`).

use weft_ports::BillingProvider;

use super::tests::{KEY, PLAN, Shared, make, run, serve};
use super::*;

#[test]
fn says_stripe_refused_a_key_it_does_not_know_and_never_says_the_key() {
    run(async {
        let base = serve(Shared::default()).await;
        let stripe = Stripe::at(&base, "sk_test_someone_elses");
        let error = stripe.price(PLAN).await.unwrap_err();
        assert_eq!(error, weft_ports::BillingError::Refused("Invalid API Key".to_owned()));
        assert!(!format!("{stripe:?}").contains("sk_test"), "the key stays out of Debug");
    });
}

#[test]
fn refuses_an_id_that_is_not_one_stripe_gives_before_sending_it() {
    run(async {
        let (hosted, ()) = make().await;
        let sent = hosted.stripe.subscription("../v1/customers").await;
        assert!(matches!(sent, Err(weft_ports::BillingError::NotFound(_))), "{sent:?}");
    });
}

#[test]
fn says_stripe_could_not_be_reached() {
    run(async {
        let stripe = Stripe::at("http://127.0.0.1:9", KEY);
        assert!(matches!(stripe.price(PLAN).await, Err(weft_ports::BillingError::Unreachable(_))));
    });
}

#[test]
fn never_follows_a_redirect_off_its_api() {
    run(async {
        let vendor = weft_testkit::redirect::Redirecting::start();
        assert!(Stripe::at(&vendor.url, KEY).price("price_plan").await.is_err());
        vendor.assert_nothing_followed();
    });
}

#[test]
fn reads_no_more_of_an_answer_without_end_than_its_most() {
    run(async {
        let vendor = weft_testkit::endless::Endless::start();
        assert!(Stripe::at(&vendor.url, KEY).price("price_plan").await.is_err());
        vendor.assert_cut_off_at(weft_ports::MOST_ANSWER);
    });
}
