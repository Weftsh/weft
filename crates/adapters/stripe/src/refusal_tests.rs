//! Of a 401 or a 403 no text of Stripe's goes past the adapter: every call of the `BillingProvider` says whom to turn to
//! instead, and the log says which call it was.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::extract::State;
use axum::http::{Method, StatusCode, Uri};
use weft_ports::{BillingError, BillingProvider, NewCheckout};

use super::api::{Api, Call};
use super::tests::{KEY, PLAN, run};
use super::*;

const WORDS: &str = "this control plane's Stripe settings need a look from whoever runs it";

/// Bodies with a made-up message and a made-up key in it: as Stripe words a refusal, with the codes that mean something
/// else in any other answer, not in its form, and not JSON.
const BODIES: [&str; 5] = [
    r#"{"error": {"message": "Madeup words of rk_live_madeup****9x7Q"}}"#,
    r#"{"error": {"code": "resource_missing", "message": "Madeup words of rk_live_madeup****9x7Q"}}"#,
    r#"{"error": {"code": "resource_missing", "param": "customer", "message": "Madeup words of rk_live_madeup****9x7Q"}}"#,
    r#"{"Madeup words": "rk_live_madeup****9x7Q"}"#,
    "<h1>Madeup words of rk_live_madeup****9x7Q</h1>",
];

/// Each call it was sent: its method and its path.
type Asked = Arc<Mutex<BTreeSet<(String, String)>>>;

/// A server on a thread of its own that answers every call with `status` and `body`: where it is, and what it is asked.
fn refusing(status: u16, body: &'static str) -> (String, Asked) {
    let asked = Asked::default();
    let answer = async move |State(asked): State<Asked>, method: Method, uri: Uri| {
        let call = (method.to_string(), uri.path().to_owned());
        asked.lock().unwrap_or_else(PoisonError::into_inner).insert(call);
        (StatusCode::from_u16(status).unwrap(), body)
    };
    let app = Router::new().fallback(answer).with_state(asked.clone());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(|| {
        run(async { axum::serve(tokio::net::TcpListener::from_std(listener).unwrap(), app).await })
    });
    (base, asked)
}

/// What every operation of the `BillingProvider` ends with.
async fn every_operation(stripe: &Stripe) -> [(&'static str, Option<BillingError>); 14] {
    let team = TeamId::parse("team_acme").unwrap();
    let checkout = |code: Option<&str>| NewCheckout {
        team: team.clone(),
        price: PLAN.to_owned(),
        quantity: 2,
        customer: Some("cus_1".to_owned()),
        promo_code: code.map(str::to_owned),
        success_url: "https://weft.test/paid".to_owned(),
        cancel_url: "https://weft.test/back".to_owned(),
    };
    [
        ("price", stripe.price(PLAN).await.err()),
        ("takes_code", stripe.takes_code("EARLY").await.err()),
        ("start_checkout", stripe.start_checkout(&checkout(None)).await.err()),
        ("start_checkout with a code", stripe.start_checkout(&checkout(Some("EARLY"))).await.err()),
        ("checkout", stripe.checkout("cs_1").await.err()),
        ("expire_checkout", stripe.expire_checkout("cs_1").await.err()),
        ("subscription", stripe.subscription("sub_1").await.err()),
        ("set_quantity", stripe.set_quantity("sub_1", "si_1", 3).await.err()),
        ("cancel", stripe.cancel("sub_1").await.err()),
        ("portal", stripe.portal("cus_1", "https://weft.test/back").await.err()),
        ("make_customer", stripe.make_customer(&team, None).await.err()),
        ("credit_balance", stripe.credit_balance("cus_1", 500, "ref_1", "Weft referral").await.err()),
        ("credits", stripe.credits("cus_1").await.err()),
        ("paid_invoices", stripe.paid_invoices("cus_1").await.err()),
    ]
}

#[test]
fn of_a_401_or_a_403_every_operation_says_whom_to_turn_to_and_nothing_of_what_stripe_said() {
    for (status, body) in [401, 403].into_iter().flat_map(|status| BODIES.map(|body| (status, body))) {
        let (base, _) = refusing(status, body);
        for (operation, error) in run(every_operation(&Stripe::at(&base, KEY, PLAN))) {
            let error = error.unwrap();
            assert_eq!(error, BillingError::Refused(WORDS.to_owned()), "{operation}: {status} {body}");
            let shown = format!("{error} {error:?}");
            for part in ["Madeup", "rk_live", "madeup", "9x7Q"] {
                assert!(!shown.contains(part), "{operation}: {part} in {shown}");
            }
        }
    }
}

/// Every call the operations make, each made again on this thread, which is the one `traced` hears.
#[test]
fn the_log_says_the_status_and_the_call_of_a_401_or_a_403_and_nothing_else() {
    weft_testkit::heard_on_every_thread();
    for status in [401, 403] {
        let (base, asked) = refusing(status, BODIES[0]);
        run(every_operation(&Stripe::at(&base, KEY, PLAN)));
        let asked = asked.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let api = Api::at(&base, KEY, PLAN);
        let mut calls = BTreeSet::new();
        for (method, path) in asked {
            let call = match method.as_str() {
                "GET" => Call::Get(&[]),
                "DELETE" => Call::Delete,
                _ => Call::Post(&[("customer", "cus_1")]),
            };
            let path = format!("{path}?expand[]=discounts");
            let (said, events) = weft_testkit::traced(|| api.call(call, &path, "customer cus_1"));
            assert!(said.is_err());
            let ours: Vec<_> = events.into_iter().filter(|e| e.target.starts_with("weft")).collect();
            let [line] = ours.as_slice() else { panic!("one line for {method} {path}: {ours:?}") };
            assert_eq!(
                (line.level.as_str(), line.message()),
                ("ERROR", &*format!("Stripe refused: {WORDS}"))
            );
            assert_eq!(line.fields.keys().collect::<Vec<_>>(), ["call", "message", "status"]);
            assert_eq!(line.fields["status"], status.to_string());
            calls.insert(line.fields["call"].clone());
        }
        let calls: Vec<_> = calls.iter().map(String::as_str).collect();
        assert_eq!(
            calls,
            [
                "DELETE /v1/subscriptions/{id}",
                "GET /v1/checkout/sessions/{id}",
                "GET /v1/customers/{id}/balance_transactions",
                "GET /v1/invoices",
                "GET /v1/prices/{id}",
                "GET /v1/promotion_codes",
                "GET /v1/subscriptions/{id}",
                "POST /v1/billing_portal/sessions",
                "POST /v1/checkout/sessions",
                "POST /v1/checkout/sessions/{id}/expire",
                "POST /v1/customers",
                "POST /v1/customers/{id}/balance_transactions",
                "POST /v1/subscriptions/{id}",
            ]
        );
    }
}

/// A person has to read what is wrong with what they typed, and that is for them, not for whoever runs the control plane.
#[test]
fn a_400_keeps_stripes_words_and_is_no_line_in_the_log() {
    weft_testkit::heard_on_every_thread();
    let (base, _) = refusing(400, r#"{"error": {"message": "Promotion code not found or inactive"}}"#);
    let api = Api::at(&base, KEY, PLAN);
    let (said, events) = weft_testkit::traced(|| api.call(Call::Post(&[]), "/v1/checkout/sessions", "price"));
    assert_eq!(said, Err(BillingError::Refused("Promotion code not found or inactive".to_owned())));
    assert!(events.iter().all(|event| !event.target.starts_with("weft")), "{events:?}");
}
