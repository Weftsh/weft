//! Stand-alone checks of the Stripe adapter against the in-process stand-in (`tests.rs`).

use weft_ports::BillingProvider;

use super::tests::{KEY, PLAN, Shared, make, run, serve};
use super::*;

/// Listens once, on a port of its own, and answers any call with `answer` and no more: the address it listens at.
fn answering(answer: &'static str) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = std::io::Read::read(&mut stream, &mut [0; 4096]);
        std::io::Write::write_all(&mut stream, answer.as_bytes()).unwrap();
    });
    base
}

#[test]
fn an_answer_that_did_not_arrive_whole_is_stripe_unreached_not_a_price_that_is_wrong() {
    for cut in [
        "HTTP/1.1 200 OK\r\ncontent-length: 900\r\n\r\n{\"id\": \"price_plan\", \"curr",
        "HTTP/1.1 200 OK\r\ncontent-length: 26\r\nconnection: close\r\n\r\n{\"id\": \"price_plan\", \"curr",
    ] {
        let said = run(Stripe::at(&answering(cut), KEY, PLAN, &Trust::default()).price(PLAN));
        // The control plane starts when Stripe cannot be reached, and refuses to for a price that is not the plan.
        assert!(matches!(said, Err(weft_ports::BillingError::Unreachable(_))), "{said:?}");
    }
}

#[test]
fn keeps_the_plans_own_quantity_when_the_operator_adds_another_item() {
    run(async {
        let (hosted, ()) = make().await;
        let sold =
            |id: &str, price: &str| serde_json::json!({ "id": id, "quantity": 1, "price": { "id": price } });
        let both = serde_json::json!({ "id": "sub_1", "customer": "cus_1", "status": "active",
            "cancel_at_period_end": false, "metadata": { "weft_team": "team_acme" },
            "items": { "data": [sold("si_support", "price_support"), sold("si_plan", PLAN)] } });
        super::tests::held(&hosted.account).subscriptions.insert("sub_1".to_owned(), both);
        let read = hosted.stripe.subscription("sub_1").await.unwrap();
        let set = hosted.stripe.set_quantity("sub_1", &read.item.unwrap(), 4).await.unwrap();
        assert_eq!((set.item.as_deref(), set.quantity), (Some("si_plan"), 4));
        let items = super::tests::held(&hosted.account).subscriptions["sub_1"]["items"]["data"].clone();
        assert_eq!(
            (&items[0]["quantity"], &items[1]["quantity"]),
            (&1.into(), &4.into()),
            "support stays one"
        );
    });
}

#[test]
fn says_stripe_refused_a_key_it_does_not_know_and_never_says_the_key() {
    run(async {
        let base = serve(Shared::default()).await;
        let stripe = Stripe::at(&base, "sk_test_someone_elses", PLAN, &Trust::default());
        let error = stripe.price(PLAN).await.unwrap_err();
        assert_eq!(error, weft_ports::BillingError::Refused(api::SETTINGS.to_owned()));
        assert!(!format!("{stripe:?}").contains("sk_test"), "the key stays out of Debug");
    });
}

/// The pass over every plan acts on `Refused`: only `BillingEvents` tells a key that may not do a thing apart.
#[test]
fn a_403_is_a_refusal_in_wefts_words_to_a_call_of_the_billing_provider() {
    let no = "HTTP/1.1 403 Forbidden\r\ncontent-length: 33\r\nconnection: close\r\n\r\n{\"error\": {\"message\": \"Not you\"}}";
    let said = run(Stripe::at(&answering(no), KEY, PLAN, &Trust::default()).subscription("sub_1"));
    assert_eq!(said, Err(weft_ports::BillingError::Refused(api::SETTINGS.to_owned())));
}

/// A 404 is Stripe's word that it has no such thing only with Stripe's own code: a checkout forgets a plan on that word.
#[test]
fn a_404_that_is_not_stripes_is_not_a_subscription_gone() {
    let page = "HTTP/1.1 404 Not Found\r\ncontent-length: 14\r\nconnection: close\r\n\r\n<h1>Oops.</h1>";
    let said = run(Stripe::at(&answering(page), KEY, PLAN, &Trust::default()).subscription("sub_1"));
    assert!(matches!(said, Err(weft_ports::BillingError::Unreachable(_))), "{said:?}");
}

/// Only what lowers a balance is a credit; a page is asked for after the last transaction, credit or not.
#[test]
fn lists_the_credit_behind_a_page_of_what_a_customer_was_charged() {
    run(async {
        let (hosted, ()) = make().await;
        let customer = hosted.make_customer(&TeamId::parse("team_acme").unwrap(), None).await.unwrap();
        let id = hosted.credit_balance(&customer, 500, "ref_1", "Weft referral").await.unwrap();
        let charged = (0..100).map(|n| serde_json::json!({ "id": format!("cbt_charged_{n}"), "amount": n }));
        super::tests::held(&hosted.account).transactions.get_mut(&customer).unwrap().splice(0..0, charged);
        let credit = BalanceCredit { id, cents: 500, description: Some("Weft referral".to_owned()) };
        assert_eq!(hosted.credits(&customer).await.unwrap(), [credit]);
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
        let stripe = Stripe::at("http://127.0.0.1:9", KEY, PLAN, &Trust::default());
        assert!(matches!(stripe.price(PLAN).await, Err(weft_ports::BillingError::Unreachable(_))));
    });
}

#[test]
fn never_follows_a_redirect_off_its_api() {
    run(async {
        let vendor = weft_testkit::redirect::Redirecting::start();
        assert!(Stripe::at(&vendor.url, KEY, PLAN, &Trust::default()).price("price_plan").await.is_err());
        vendor.assert_nothing_followed();
    });
}

#[test]
fn reads_no_more_of_an_answer_without_end_than_its_most() {
    run(async {
        let vendor = weft_testkit::endless::Endless::start();
        assert!(Stripe::at(&vendor.url, KEY, PLAN, &Trust::default()).price(PLAN).await.is_err());
        vendor.assert_cut_off_at(weft_ports::MOST_ANSWER);
    });
}
