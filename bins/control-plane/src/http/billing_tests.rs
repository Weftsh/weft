//! `billing.show`, `billing.checkout`, `billing.portal` and Stripe's webhook (decision 0087), over the fake Stripe.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_crypto::HmacSha256;
use weft_adapter_fakes::{FakeStripe, PLAN_PRICE};
use weft_domain::TeamId;
use weft_ports::MessageAuth;

use super::super::router;
use super::super::tests::{TOKEN, authed, call, state};

/// The webhook secret these tests sign with: made up, as Stripe's look.
pub(crate) const SECRET: &str = "whsec_test_test_test_test_test_test";

/// The test clock's second: `ManualClock::at(1_000)`.
const NOW: u64 = 1;

pub(super) fn billing() -> (Router, Arc<FakeStripe>) {
    let stripe = Arc::new(FakeStripe::default());
    (router(state().with_stripe(stripe.clone(), SECRET, PLAN_PRICE)), stripe)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `t=<at>,v1=<HMAC-SHA256 of <at>.<body> under secret>`.
pub(super) fn signature(secret: &str, at: u64, body: &str) -> String {
    let tag = HmacSha256::new(secret).sign(format!("{at}.{body}").as_bytes());
    format!("t={at},v1={}", hex(&tag))
}

pub(super) async fn deliver(app: &Router, signature: Option<String>, body: &str) -> (StatusCode, Value) {
    let mut request = Request::builder().method(Method::POST).uri("/v1/webhooks/stripe");
    if let Some(signature) = signature {
        request = request.header("stripe-signature", signature);
    }
    let response = app.clone().oneshot(request.body(Body::from(body.to_owned())).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

fn event(kind: &str, object: &str, id: &str) -> String {
    json!({"id": "evt_1", "type": kind, "data": {"object": {"id": id, "object": object, "status": "active"}}})
        .to_string()
}

/// The team checks out, pays at the link, and Stripe's signed word of the session arrives.
pub(super) async fn paid(app: &Router, stripe: &FakeStripe) -> (StatusCode, Value) {
    let (status, link) = authed(app, Method::POST, "/v1/billing/checkout", None).await;
    assert_eq!(status, StatusCode::OK, "{link}");
    let session = stripe.sessions_for(&TeamId::first()).remove(0).id;
    stripe.pay(&session);
    let body = event("checkout.session.completed", "checkout.session", &session);
    deliver(app, Some(signature(SECRET, NOW, &body)), &body).await
}

#[tokio::test]
async fn a_control_plane_given_no_stripe_settings_bills_nobody() {
    let app = router(state());
    let (status, shown) = authed(&app, Method::GET, "/v1/billing", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        shown,
        json!({"bills": false, "says": "this control plane does not bill", "servers": 0, "may_deploy": true})
    );
    for path in ["/v1/billing/checkout", "/v1/billing/portal"] {
        let (status, refused) = authed(&app, Method::POST, path, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {refused}");
    }
    let body = event("customer.subscription.updated", "subscription", "sub_1");
    assert_eq!(deliver(&app, Some(signature(SECRET, NOW, &body)), &body).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn paying_at_the_checkout_link_puts_the_plan_on_once_stripes_signed_word_arrives() {
    let (app, stripe) = billing();
    let (_, before) = authed(&app, Method::GET, "/v1/billing", None).await;
    assert_eq!(before["says"], "no plan yet: free until your first app is live", "{before}");
    let (_, link) = authed(&app, Method::POST, "/v1/billing/checkout", None).await;
    assert!(link["url"].as_str().unwrap().starts_with("https://checkout.stripe.test/"), "{link}");
    assert_eq!(authed(&app, Method::POST, "/v1/billing/checkout", None).await.1, link, "the same link again");
    assert_eq!(paid(&app, &stripe).await, (StatusCode::OK, json!({"standing": "active"})));
    let (_, shown) = authed(&app, Method::GET, "/v1/billing", None).await;
    assert_eq!((shown["standing"].as_str(), shown["may_deploy"].as_bool()), (Some("active"), Some(true)));
    assert_eq!(shown["monthly_cents"], 500, "{shown}");
    let (status, again) = authed(&app, Method::POST, "/v1/billing/checkout", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{again}");
    assert_eq!(again["message"], "Already on a plan: weft billing portal");
    let (_, activity) = authed(&app, Method::GET, "/v1/activity", None).await;
    let by_stripe: Vec<&Value> =
        activity.as_array().unwrap().iter().filter(|a| a["by"] == "stripe").collect();
    assert_eq!(by_stripe.len(), 1, "{activity}");
    assert_eq!(by_stripe[0]["what"], "plan on: 1 server, $5.00 a month");
}

/// What the dashboard reads to show the team's plan, or no plan at all.
#[tokio::test]
async fn whoami_says_whether_this_control_plane_bills() {
    let (_, me) = authed(&router(state()), Method::GET, "/v1/me", None).await;
    assert_eq!(me.get("bills"), None, "{me}");
    let (_, me) = authed(&billing().0, Method::GET, "/v1/me", None).await;
    assert_eq!(me["bills"], true, "{me}");
}

#[tokio::test]
async fn refuses_a_delivery_not_signed_with_the_secret_or_signed_more_than_five_minutes_off() {
    let (app, stripe) = billing();
    authed(&app, Method::POST, "/v1/billing/checkout", None).await;
    let session = stripe.sessions_for(&TeamId::first()).remove(0).id;
    stripe.pay(&session);
    let body = event("checkout.session.completed", "checkout.session", &session);
    for (why, header) in [
        ("no signature", None),
        ("another secret", Some(signature("whsec_someone_else", NOW, &body))),
        ("another body", Some(signature(SECRET, NOW, "{}"))),
        ("six minutes later", Some(signature(SECRET, NOW + 360, &body))),
        ("no time", Some(signature(SECRET, NOW, &body).replace("t=1,", ""))),
    ] {
        let (status, refused) = deliver(&app, header, &body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{why}: {refused}");
    }
    assert_eq!(authed(&app, Method::GET, "/v1/billing", None).await.1["standing"], "none", "nothing stored");
    let good = signature(SECRET, NOW, &body);
    let tag = good.split("v1=").nth(1).unwrap();
    let either = format!("t={NOW},v1={},v1={tag}", hex(&[0; 32]));
    assert_eq!(deliver(&app, Some(either), &body).await.0, StatusCode::OK, "any of its v1 may match");
}

#[tokio::test]
async fn an_event_about_a_subscription_weft_did_not_make_is_answered_and_ignored() {
    let (app, _) = billing();
    let body = event("customer.subscription.updated", "subscription", "sub_someone_elses");
    let (status, answer) = deliver(&app, Some(signature(SECRET, NOW, &body)), &body).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer, json!({"ignored": "customer.subscription.updated"}));
    let invoice = event("invoice.paid", "invoice", "in_1");
    let (status, answer) = deliver(&app, Some(signature(SECRET, NOW, &invoice)), &invoice).await;
    assert_eq!((status, answer), (StatusCode::OK, json!({"ignored": "invoice.paid"})));
}

#[tokio::test]
async fn a_lapsed_plan_says_so_and_what_to_do() {
    let (app, stripe) = billing();
    paid(&app, &stripe).await;
    let subscription = stripe.subscriptions_for(&TeamId::first()).remove(0).id;
    stripe.set_status(&subscription, "canceled");
    let body = event("customer.subscription.deleted", "subscription", &subscription);
    let (status, answer) = deliver(&app, Some(signature(SECRET, NOW, &body)), &body).await;
    assert_eq!((status, answer), (StatusCode::OK, json!({"standing": "lapsed"})));
    let (_, shown) = authed(&app, Method::GET, "/v1/billing", None).await;
    assert_eq!(shown["says"], "lapsed: new deploys and servers wait for a card (weft billing checkout)");
    assert_eq!(shown["may_deploy"], false, "{shown}");
    assert_eq!(shown.get("period_end"), None, "nothing renews: {shown}");
}

#[tokio::test]
async fn the_portal_is_for_a_team_with_a_plan() {
    let (app, stripe) = billing();
    let (status, refused) = authed(&app, Method::POST, "/v1/billing/portal", None).await;
    assert_eq!(
        (status, refused["message"].as_str()),
        (StatusCode::CONFLICT, Some("No plan yet: weft billing checkout"))
    );
    paid(&app, &stripe).await;
    let (status, portal) = authed(&app, Method::POST, "/v1/billing/portal", None).await;
    assert_eq!(status, StatusCode::OK, "{portal}");
    assert!(portal["url"].as_str().unwrap().starts_with("https://billing.stripe.test/"), "{portal}");
}

/// Billing is a person's: an agent token, scoped to a project, reaches none of it.
#[tokio::test]
async fn an_agent_token_is_refused_billing() {
    let (app, stripe) = billing();
    call(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"})), Some(TOKEN))
        .await;
    let scoped = json!({"name": "claude", "project": "shop", "reach": "production"});
    let (_, made) = call(&app, Method::POST, "/v1/tokens", Some(scoped), Some(TOKEN)).await;
    let agent = made["token"].as_str().unwrap().to_owned();
    for (method, path) in [
        (Method::GET, "/v1/billing"),
        (Method::POST, "/v1/billing/checkout"),
        (Method::POST, "/v1/billing/portal"),
    ] {
        let (status, refused) = call(&app, method.clone(), path, None, Some(&agent)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}: {refused}");
    }
    assert_eq!(stripe.sessions_for(&TeamId::first()), [], "no checkout was made");
}

#[tokio::test]
async fn checkout_forwards_promo_code_and_refuses_unknown_codes_with_400() {
    let (app, stripe) = billing();
    let (status, first) = authed(&app, Method::POST, "/v1/billing/checkout", None).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let (status, with_promo) =
        authed(&app, Method::POST, "/v1/billing/checkout", Some(json!({"promo_code": "ADMINREMIX"}))).await;
    assert_eq!(status, StatusCode::OK, "{with_promo}");
    assert_ne!(with_promo["url"], first["url"], "a promo code makes a fresh session");
    let sessions = stripe.sessions_for(&TeamId::first());
    assert_eq!(sessions.len(), 2);
    assert_eq!(stripe.asked_for(&sessions[1].id).unwrap().promo_code.as_deref(), Some("ADMINREMIX"));
    let (status, refused) =
        authed(&app, Method::POST, "/v1/billing/checkout", Some(json!({"promo_code": "INVALID"}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    assert_eq!(refused["code"], "invalid_input");
    assert!(refused["message"].as_str().unwrap_or_default().contains("Promotion code not found or inactive"));
}

#[tokio::test]
async fn the_plan_answers_what_a_month_costs_after_the_subscriptions_discount() {
    let (app, stripe) = billing();
    authed(&app, Method::POST, "/v1/billing/checkout", None).await;
    paid(&app, &stripe).await;
    let (_, shown) = authed(&app, Method::GET, "/v1/billing", None).await;
    assert_eq!(shown["says"], "on: 1 server, $5.00 a month", "{shown}");
    let subscription = stripe.subscriptions_for(&TeamId::first()).remove(0).id;
    let coupon = |percent: u32| weft_domain::Discount {
        name: None,
        percent_off: Some(percent),
        amount_off: None,
        currency: None,
        duration: "forever".to_owned(),
        duration_in_months: None,
        ends_at: None,
    };
    // EARLY25, applied at Stripe with no webhook: the next read says the discounted price.
    stripe.set_discounts(&subscription, vec![coupon(8_000)]);
    let (_, shown) = authed(&app, Method::GET, "/v1/billing", None).await;
    assert_eq!(shown["says"], "on: 1 server, $1.00 a month (80% off forever)", "{shown}");
    assert_eq!(shown["monthly_cents"], 100, "{shown}");
    // AdminRemix's 100% off forever.
    stripe.set_discounts(&subscription, vec![coupon(10_000)]);
    let (_, shown) = authed(&app, Method::GET, "/v1/billing", None).await;
    assert_eq!(shown["says"], "on: 1 server, $0.00 a month (100% off forever)", "{shown}");
    assert_eq!(shown["monthly_cents"], 0, "{shown}");
}

/// Stripe's API answering each of `subscriptions` by its id, and any other as Stripe says it has none, behind the adapter
/// an operator's control plane has.
async fn over_the_adapter(subscriptions: Vec<Value>) -> Router {
    use axum::Json;
    use axum::extract::Path;
    use axum::routing::get;
    let read = move |Path(id): Path<String>| {
        let found = subscriptions.iter().find(|s| s["id"] == id.as_str()).cloned();
        let missing = json!({"error": {"type": "invalid_request_error", "code": "resource_missing", "param": "id",
            "message": format!("No such subscription: '{id}'")}});
        async move { found.map(Json).ok_or((StatusCode::NOT_FOUND, Json(missing))) }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let api = Router::new().route("/v1/subscriptions/{id}", get(read));
    tokio::spawn(async move { axum::serve(listener, api).await });
    let stripe = weft_adapter_stripe::Stripe::at(&base, "sk_test_stand_in", PLAN_PRICE);
    router(state().with_stripe(Arc::new(stripe), SECRET, PLAN_PRICE))
}

#[tokio::test]
async fn what_the_operator_sells_besides_weft_is_acknowledged_and_an_unclear_plan_is_asked_for_again() {
    let sold = |id: &str, team: &Value, status: &str| {
        let item = |id: &str| json!({"id": id, "quantity": 1, "price": {"id": format!("price_{id}")}});
        json!({"id": id, "customer": "cus_1", "status": status, "cancel_at_period_end": false,
            "metadata": team, "items": {"data": [item("si_1"), item("si_2")]}})
    };
    let ours = json!({"weft_team": TeamId::first().as_str()});
    let app = over_the_adapter(vec![
        sold("sub_other", &json!({}), "active"),
        sold("sub_ours", &ours, "active"),
        sold("sub_over", &ours, "canceled"),
    ])
    .await;
    for (id, answered) in [
        // Stripe turns off an endpoint that keeps failing: nothing of the operator's own may.
        ("sub_other", StatusCode::OK),
        ("sub_gone", StatusCode::OK),
        ("sub_ours", StatusCode::SERVICE_UNAVAILABLE),
        ("sub_over", StatusCode::OK),
    ] {
        let body = event("customer.subscription.updated", "subscription", id);
        let (status, said) = deliver(&app, Some(signature(SECRET, NOW, &body)), &body).await;
        assert_eq!(status, answered, "{id}: {said}");
    }
}
