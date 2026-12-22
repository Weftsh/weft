//! Outbound webhooks at `/v1/hooks` (decision 0209): created with a secret shown once, listed without it, a
//! private address refused, the secret rotated, and a test delivery queued.

use axum::http::{Method, StatusCode};
use serde_json::json;

use super::router;
use super::tests::{authed, state};

#[tokio::test]
async fn creates_lists_rotates_and_queues_a_test_delivery() {
    let app = router(state());
    let (status, created) = authed(
        &app,
        Method::POST,
        "/v1/hooks",
        Some(json!({"url": "https://hooks.example.com/weft", "events": ["deploy.succeeded"]})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(created["id"], "whook_1");
    assert_eq!(created["url"], "https://hooks.example.com/weft");
    assert_eq!(created["events"], json!(["deploy.succeeded"]));
    assert_eq!(created["enabled"], true);
    assert!(created["secret"].as_str().unwrap_or("").starts_with("whsec_"), "{created}");

    let (status, list) = authed(&app, Method::GET, "/v1/hooks", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().map(Vec::len), Some(1));
    assert!(!list.to_string().contains("whsec_"), "{list}");
    assert!(!list.to_string().contains("secret"), "{list}");

    let (status, rotated) = authed(&app, Method::POST, "/v1/hooks/whook_1/rotate", Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let secret = rotated["secret"].as_str().unwrap_or("");
    assert!(secret.starts_with("whsec_"), "{rotated}");
    assert_ne!(secret, created["secret"].as_str().unwrap_or(""));

    let (status, tested) = authed(&app, Method::POST, "/v1/hooks/whook_1/test", Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(tested["event"], "deploy.succeeded");

    let (status, deliveries) = authed(&app, Method::GET, "/v1/hooks/whook_1/deliveries", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(deliveries[0]["event"], "deploy.succeeded");
    assert_eq!(deliveries[0]["status"], "pending");
    assert_eq!(deliveries[0]["tries"], 0);
}

#[tokio::test]
async fn refuses_a_private_address_and_accepts_events_as_a_string() {
    let app = router(state());
    let (status, body) = authed(
        &app,
        Method::POST,
        "/v1/hooks",
        Some(json!({"url": "https://127.0.0.1/hook", "events": ["deploy.succeeded"]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body["message"].as_str().unwrap_or("").contains("not a webhook URL"), "{body}");

    let (status, created) = authed(
        &app,
        Method::POST,
        "/v1/hooks",
        Some(json!({"url": "https://hooks.example.com/weft", "events": "deploy.failed, server.offline"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["events"], json!(["deploy.failed", "server.offline"]));
}

/// `enable` in place of `enabled` was answered 200 with nothing changed, and the webhook stayed on.
#[tokio::test]
async fn refuses_a_change_that_names_no_field_it_has() {
    let app = router(state());
    let hook = json!({"url": "https://hooks.example.com/weft", "events": ["deploy.succeeded"]});
    authed(&app, Method::POST, "/v1/hooks", Some(hook)).await;
    let (status, body) = authed(&app, Method::PUT, "/v1/hooks/whook_1", Some(json!({"enable": "off"}))).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_input")), "{body}");
    let (status, body) =
        authed(&app, Method::PUT, "/v1/hooks/whook_1", Some(json!({"enabled": "off"}))).await;
    assert_eq!((status, body["enabled"].as_bool()), (StatusCode::OK, Some(false)));
}
