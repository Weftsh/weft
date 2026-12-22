//! `referrals.show` and `invoice.paid` credits (decision 0197).

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_crypto::HmacSha256;
use weft_adapter_fakes::{FakeStripe, PLAN_PRICE};
use weft_domain::{GitHubLogin, TeamBilling, TeamId};
use weft_ports::{BillingStore, MessageAuth};

use super::billing::tests::SECRET;
use super::router;
use super::scope_attack_tests::agent_token;
use super::tests::{TOKEN, call, state};

const NOW: u64 = 1;

fn invoice_paid(customer: &str, amount_paid: i64) -> String {
    json!({
        "id": "evt_invoice",
        "type": "invoice.paid",
        "data": {"object": {
            "id": "in_1",
            "object": "invoice",
            "customer": customer,
            "amount_paid": amount_paid,
            "status": "paid"
        }}
    })
    .to_string()
}

fn signature(secret: &str, at: u64, body: &str) -> String {
    let tag = HmacSha256::new(secret).sign(format!("{at}.{body}").as_bytes());
    format!("t={at},v1={}", tag.iter().map(|b| format!("{b:02x}")).collect::<String>())
}

async fn deliver(app: &Router, signature: Option<String>, body: &str) -> (StatusCode, Value) {
    let mut request = Request::builder().method(Method::POST).uri("/v1/webhooks/stripe");
    if let Some(signature) = signature {
        request = request.header("stripe-signature", signature);
    }
    let response = app.clone().oneshot(request.body(Body::from(body.to_owned())).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn member_token(state: &super::tests::State, login: &str) -> String {
    let team = TeamId::first();
    let login = GitHubLogin::parse(login).unwrap();
    state.accounts().add_member(&team, login.as_str()).await.unwrap();
    state.accounts().issue_token(&team, &weft_testkit::github_account(&login)).await.unwrap().token
}

#[tokio::test]
async fn a_member_gets_a_stable_referral_code_and_the_operator_does_not() {
    let state = state();
    let app = router(state.clone());
    let (status, refused) = call(&app, Method::GET, "/v1/referrals", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "operator has no personal code: {refused}");

    let token = member_token(&state, "octocat").await;
    let (status, shown) = call(&app, Method::GET, "/v1/referrals", None, Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "{shown}");
    assert!(shown["link"].as_str().unwrap().starts_with("https://weft.sh/r/"), "{shown}");
    assert_eq!(shown["signed_up"], 0);
    assert_eq!(shown["converted"], 0);
    assert_eq!(shown["free_months"], 0);

    let (status, again) = call(&app, Method::GET, "/v1/referrals", None, Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["code"], shown["code"]);
}

#[tokio::test]
async fn invoice_paid_credits_the_referrer_once_and_ignores_zero() {
    let stripe = Arc::new(FakeStripe::default());
    let state = state().with_stripe(Arc::clone(&stripe), SECRET, PLAN_PRICE);
    let app = router(state.clone());

    let referrer = GitHubLogin::parse("octocat").unwrap();
    let referred = GitHubLogin::parse("hubot").unwrap();
    let code = state.referrals().ensure_code(&referrer).await.unwrap();
    let team = TeamId::own(&referred);
    let row = state.referrals().attribute(Some(&code.code), &referred, &team).await.unwrap().unwrap();

    let mut billing = TeamBilling::new(team);
    billing.customer = Some("cus_referred".into());
    state.billing.save_billing(&billing).await.unwrap();

    let zero = invoice_paid("cus_referred", 0);
    let (status, answer) = deliver(&app, Some(signature(SECRET, NOW, &zero)), &zero).await;
    assert_eq!((status, answer), (StatusCode::OK, json!({"ignored": "invoice.paid"})));
    assert!(stripe.balance_credits().is_empty());

    let paid = invoice_paid("cus_referred", 500);
    let (status, answer) = deliver(&app, Some(signature(SECRET, NOW, &paid)), &paid).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["credited"], true, "{answer}");
    assert_eq!(answer["amount_cents"], 500);
    assert_eq!(stripe.balance_credits().len(), 1);
    assert!(stripe.balance_credits().contains_key(&row.id));

    let (status, answer) = deliver(&app, Some(signature(SECRET, NOW, &paid)), &paid).await;
    assert_eq!((status, answer), (StatusCode::OK, json!({"ignored": "invoice.paid"})));
    assert_eq!(stripe.balance_credits().len(), 1);

    let listed = state.referrals().show(&referrer).await.unwrap();
    assert_eq!(listed.stats.signed_up, 1);
    assert_eq!(listed.stats.converted, 1);
    assert_eq!(listed.stats.free_months, 1);
}

#[tokio::test]
async fn referrals_show_refuses_an_agent_token() {
    let app = router(state());
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await;
    let agents = agent_token(&app, "production").await;
    for (method, path) in [(Method::GET, "/v1/referrals"), (Method::POST, "/v1/referrals/copied")] {
        let (status, refused) = call(&app, method, path, None, Some(&agents)).await;
        assert_eq!((status, refused["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")), "{path}");
    }
}

#[tokio::test]
async fn copying_the_link_answers_the_same_view() {
    let state = state();
    let app = router(state.clone());
    let token = member_token(&state, "octocat").await;
    let (status, shown) = call(&app, Method::GET, "/v1/referrals", None, Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "{shown}");
    let (status, copied) =
        call(&app, Method::POST, "/v1/referrals/copied", Some(json!({})), Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "{copied}");
    assert_eq!(copied["code"], shown["code"]);
    assert_eq!(copied["link"], shown["link"]);
}
