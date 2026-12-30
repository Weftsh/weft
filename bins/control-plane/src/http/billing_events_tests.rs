//! Stripe's webhook answers as soon as an event is kept, and the event is handled after (decision 0087,
//! `specs/tla/PlanStanding.tla`).

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::{FakeStripe, ManualClock, PLAN_PRICE};
use weft_domain::TeamId;
use weft_domain::billing::STRIPE_EVENT_LEASE;
use weft_ports::BillingStore;
use weft_reach::Trust;
use weft_testkit::time_that_ran::Limit;

use super::super::router;
use super::super::tests::{State, authed, state};
use super::tests::{SECRET, billing, deliver, signature, told};
use crate::stripe_events::{handle_due, run};

/// Stripe hangs up after about twenty seconds. What it is told has to come well before.
const SOON: Duration = Duration::from_secs(5);

fn event(id: &str, kind: &str, object: &Value) -> String {
    json!({"id": id, "type": kind, "data": {"object": object}}).to_string()
}

async fn delivered(app: &Router, body: &str) -> (StatusCode, Value) {
    let answer = deliver(app, Some(signature(SECRET, 1, body)), body);
    Limit::of(SOON).wait_for(answer).await.expect("Stripe is answered while it still listens")
}

/// The team's one checkout, paid at Stripe, and Stripe's word of it, of its subscription, and of its invoice.
async fn first_payment(app: &Router, stripe: &FakeStripe) -> [String; 3] {
    authed(app, Method::POST, "/v1/billing/checkout", None).await;
    let session = stripe.sessions_for(&TeamId::first()).remove(0).id;
    stripe.pay(&session);
    let subscription = stripe.subscriptions_for(&TeamId::first()).remove(0);
    let invoice = json!({"id": "in_1", "object": "invoice", "customer": subscription.customer,
        "subscription": subscription.id, "amount_paid": 500});
    [
        event("evt_1", "checkout.session.completed", &json!({"id": session, "object": "checkout.session"})),
        event(
            "evt_2",
            "customer.subscription.created",
            &json!({"id": subscription.id, "object": "subscription"}),
        ),
        event("evt_3", "invoice.paid", &invoice),
    ]
}

#[tokio::test]
async fn a_delivery_is_answered_while_the_teams_billing_is_locked() {
    let (state, app, stripe) = billing();
    let events = first_payment(&app, &stripe).await;
    let held = state.billing.lock_billing(&TeamId::first()).await.unwrap();
    for body in &events {
        let (status, answer) = delivered(&app, body).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }
    state.billing.unlock_billing(held).await;
}

/// A control plane whose Stripe is `api`.
async fn answered_by(api: Router) -> State {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, api).await });
    let stripe = weft_adapter_stripe::Stripe::at(&base, "sk_test_stand_in", PLAN_PRICE, &Trust::default());
    state().with_stripe(Arc::new(stripe), SECRET, PLAN_PRICE)
}

#[tokio::test]
async fn a_delivery_is_answered_while_stripe_itself_does_not_answer() {
    let app = router(answered_by(Router::new().fallback(std::future::pending::<StatusCode>)).await);
    for (id, kind, object) in [
        ("evt_1", "checkout.session.completed", json!({"id": "cs_1", "object": "checkout.session"})),
        ("evt_2", "customer.subscription.updated", json!({"id": "sub_1", "object": "subscription"})),
        (
            "evt_3",
            "invoice.paid",
            json!({"id": "in_1", "object": "invoice", "subscription": "sub_1", "amount_paid": 500}),
        ),
    ] {
        let (status, answer) = delivered(&app, &event(id, kind, &object)).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }
}

async fn standing(app: &Router) -> Value {
    authed(app, Method::GET, "/v1/billing", None).await.1["standing"].clone()
}

async fn told_by_stripe(app: &Router) -> usize {
    let (_, activity) = authed(app, Method::GET, "/v1/activity", None).await;
    activity.as_array().unwrap().iter().filter(|entry| entry["by"] == "stripe").count()
}

/// Waits for `what`, which the loop does in its own time.
async fn until<F: Future<Output = bool>>(what: &str, done: impl Fn() -> F) {
    let looked = async {
        while !done().await {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    Limit::of(SOON).wait_for(looked).await.unwrap_or_else(|_| panic!("{what}"));
}

/// The lock is held as whatever changes the plan holds it. The events' effect is there as soon as it is free.
#[tokio::test]
async fn what_an_event_was_sent_for_is_done_once_the_lock_is_free() {
    let (state, app, stripe) = billing();
    let events = first_payment(&app, &stripe).await;
    let held = state.billing.lock_billing(&TeamId::first()).await.unwrap();
    tokio::spawn(run(state.clone()));
    for body in &events {
        assert_eq!(delivered(&app, body).await.0, StatusCode::OK);
    }
    assert_eq!(standing(&app).await, "none", "another holds the lock");
    state.billing.unlock_billing(held).await;
    until("the plan is on", || async { standing(&app).await == "active" }).await;
    until("every event is handled", || async { state.billing.events_waiting().is_empty() }).await;
    assert_eq!(told_by_stripe(&app).await, 1);
}

/// Two control planes on one store, Stripe sending each event to both, and one of them stopping with an event in hand.
#[tokio::test]
async fn an_event_outlives_the_control_plane_that_took_it_and_counts_once() {
    let (mut first, _, stripe) = billing();
    let clock = Arc::new(ManualClock::at(1_000));
    first.clock = clock.clone();
    let second = first.clone();
    let (one, other) = (router(first.clone()), router(second.clone()));
    for body in first_payment(&one, &stripe).await {
        for app in [&one, &other, &one] {
            assert_eq!(delivered(app, &body).await.0, StatusCode::OK);
        }
    }
    assert_eq!(first.billing.events_waiting().len(), 3, "each once");
    let taken = first.plan().unwrap().take().await.unwrap().unwrap();
    drop(first);
    handle_due(&second).await;
    assert_eq!(second.billing.events_waiting(), [taken.event.id], "whoever has it may still be at it");
    clock.advance(STRIPE_EVENT_LEASE);
    handle_due(&second).await;
    assert_eq!(second.billing.events_waiting(), [""; 0]);
    assert_eq!((standing(&other).await, told_by_stripe(&other).await), (json!("active"), 1));
}

#[tokio::test]
async fn an_event_that_cannot_be_kept_is_stripes_to_send_again() {
    let (state, app, stripe) = billing();
    let [body, ..] = first_payment(&app, &stripe).await;
    state.billing.refuse_events(true);
    assert_eq!(delivered(&app, &body).await.0, StatusCode::SERVICE_UNAVAILABLE);
    state.billing.refuse_events(false);
    told(&state, &app, &body).await;
    assert_eq!(standing(&app).await, "active");
}

#[tokio::test]
async fn nothing_refused_or_ignored_is_kept() {
    let (state, app, _) = billing();
    let good =
        event("evt_1", "customer.subscription.updated", &json!({"id": "sub_1", "object": "subscription"}));
    let nameless = json!({"type": "customer.subscription.updated",
        "data": {"object": {"id": "sub_1", "object": "subscription"}}})
    .to_string();
    for (body, signed, answered) in [
        (good.as_str(), signature("whsec_someone_else", 1, &good), StatusCode::BAD_REQUEST),
        (good.as_str(), signature(SECRET, 1 + 360, &good), StatusCode::BAD_REQUEST),
        ("{}", signature(SECRET, 1, "{}"), StatusCode::BAD_REQUEST),
        (nameless.as_str(), signature(SECRET, 1, &nameless), StatusCode::BAD_REQUEST),
    ] {
        let (status, answer) = deliver(&app, Some(signed), body).await;
        assert_eq!(status, answered, "{body}: {answer}");
    }
    for (kind, object) in [("invoice.created", "invoice"), ("charge.succeeded", "charge")] {
        let (status, answer) =
            delivered(&app, &event("evt_2", kind, &json!({"id": "x_1", "object": object}))).await;
        assert_eq!((status, answer), (StatusCode::OK, json!({"ignored": kind})));
    }
    assert_eq!(state.billing.events_waiting(), [""; 0]);
}

/// A status Stripe added since: what was known stands, and the event waits for a word Weft knows.
#[tokio::test]
async fn an_event_that_could_not_be_handled_is_tried_again_until_it_is() {
    let (mut state, _, stripe) = billing();
    let clock = Arc::new(ManualClock::at(1_000));
    state.clock = clock.clone();
    let app = router(state.clone());
    let [_, body, _] = first_payment(&app, &stripe).await;
    let subscription = stripe.subscriptions_for(&TeamId::first()).remove(0).id;
    stripe.set_status(&subscription, "resting");
    told(&state, &app, &body).await;
    for _ in 0..20 {
        clock.advance(Duration::from_secs(60 * 60));
        handle_due(&state).await;
    }
    assert_eq!((state.billing.events_waiting().len(), standing(&app).await), (1, json!("none")));
    stripe.set_status(&subscription, "active");
    clock.advance(Duration::from_secs(60 * 60));
    handle_due(&state).await;
    assert_eq!((state.billing.events_waiting().len(), standing(&app).await), (0, json!("active")));
}

/// Stripe never answers for one subscription, of which it sends many events. Another team pays.
#[tokio::test]
async fn an_event_that_hangs_holds_up_no_other_teams() {
    use axum::Json;
    use axum::extract::Path;
    use axum::routing::get;
    let other = TeamId::parse("team_other").unwrap();
    let theirs = json!({"id": "sub_theirs", "customer": "cus_1", "status": "active", "cancel_at_period_end": false,
        "metadata": {"weft_team": other.as_str()},
        "items": {"data": [{"id": "si_1", "quantity": 1, "price": {"id": PLAN_PRICE}, "current_period_end": 9}]}});
    let read = move |Path(id): Path<String>| async move {
        if id != "sub_theirs" {
            std::future::pending::<()>().await;
        }
        Json(theirs)
    };
    let state = answered_by(Router::new().route("/v1/subscriptions/{id}", get(read))).await;
    let app = router(state.clone());
    tokio::spawn(run(state.clone()));
    let of = |id: &str, subscription: &str| {
        event(id, "customer.subscription.updated", &json!({"id": subscription, "object": "subscription"}))
    };
    for n in 0..10 {
        delivered(&app, &of(&format!("evt_{n}"), "sub_hangs")).await;
    }
    delivered(&app, &of("evt_theirs", "sub_theirs")).await;
    let on = || async { state.billing.billing(&other).await.unwrap().is_some_and(|b| b.standing.is_on()) };
    until("the other team's plan is on", on).await;
    assert_eq!(state.billing.events_waiting().len(), 10);
}
