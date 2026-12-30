//! What a person reads who asks for a checkout or the portal of a control plane whose Stripe answers 401 or 403: the real
//! adapter against a server here, so that it holds the whole way from Stripe's answer to the API's.

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::PLAN_PRICE;
use weft_adapter_stripe::Stripe;
use weft_reach::Trust;

use super::super::router;
use super::super::tests::{State, authed};
use super::tests::{SECRET, billing, paid};

/// Where a server is that answers every call with `status` and a made-up message with a made-up key in it.
async fn refusing(status: StatusCode) -> String {
    let said = json!({"error": {"message": "Madeup words of rk_live_madeup****9x7Q"}}).to_string();
    let app = Router::new().fallback(async move || (status, said));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

async fn says_whom_to_turn_to(state: State, path: &str, body: Option<Value>) {
    for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
        let stripe =
            Arc::new(Stripe::at(&refusing(status).await, "sk_test_stand_in", PLAN_PRICE, &Trust::default()));
        let app = router(state.clone().with_stripe(stripe, SECRET, PLAN_PRICE));
        let (answered, refused) = authed(&app, Method::POST, path, body.clone()).await;
        assert_eq!(answered, StatusCode::BAD_REQUEST, "{path}, {status}: {refused}");
        // The whole body: nothing of what Stripe said is anywhere in it.
        let words = "Stripe refused: this control plane's Stripe settings need a look from whoever runs it";
        assert_eq!(refused, json!({"code": "invalid_input", "message": words}), "{path}, {status}");
    }
}

#[tokio::test]
async fn a_checkout_stripe_answers_401_or_403_says_whom_to_turn_to() {
    let (state, ..) = billing();
    says_whom_to_turn_to(state.clone(), "/v1/billing/checkout", None).await;
    says_whom_to_turn_to(state, "/v1/billing/checkout", Some(json!({"promo_code": "EARLY"}))).await;
}

#[tokio::test]
async fn a_portal_stripe_answers_401_or_403_says_whom_to_turn_to() {
    let (state, app, stripe) = billing();
    paid(&state, &app, &stripe).await;
    says_whom_to_turn_to(state, "/v1/billing/portal", None).await;
}
