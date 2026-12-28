//! Outbound webhooks at `/v1/hooks` (decision 0209): created with a secret shown once, listed without it, a
//! private address refused, the secret rotated, and a test delivery queued.

use axum::http::{Method, StatusCode};
use serde_json::json;
use weft_adapter_fakes::ManualClock;
use weft_domain::{LEFT_OUT_TOLD_FOR, TeamId, WebhookEventType};
use weft_ports::{Clock, WebhookStore};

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

/// It could be asked for though nothing raises it, and whoever asked heard nothing. One that asked before is still read.
#[tokio::test]
async fn refuses_an_event_nothing_sends_and_still_reads_a_webhook_that_asked_for_it() {
    let state = state();
    let kept = [WebhookEventType::BackupCompleted];
    let url = "https://hooks.example.com/old";
    let old = state.hooks().create(&TeamId::first(), url, &kept, true).await.unwrap().endpoint.id;
    let app = router(state);
    let (_, list) = authed(&app, Method::GET, "/v1/hooks", None).await;
    assert_eq!(list[0]["events"], json!(["backup.completed"]));
    let hook =
        json!({"url": "https://hooks.example.com/weft", "events": ["deploy.failed", "backup.completed"]});
    let path = format!("/v1/hooks/{old}");
    for (method, path, body) in [
        (Method::POST, "/v1/hooks".to_owned(), hook),
        (Method::PUT, path.clone(), json!({"events": "backup.completed"})),
        (Method::POST, format!("{path}/test"), json!({"event": "backup.completed"})),
    ] {
        let (status, refused) = authed(&app, method, &path, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
        assert!(
            refused["message"].as_str().unwrap().contains("`backup.completed` is not sent yet"),
            "{refused}"
        );
    }
    let (status, changed) = authed(&app, Method::PUT, &path, Some(json!({"enabled": "off"}))).await;
    assert_eq!((status, &changed["enabled"]), (StatusCode::OK, &json!(false)), "changed as any other");
}

/// It was sent `deploy.succeeded`, which its receiver had not asked for.
#[tokio::test]
async fn a_test_is_of_an_event_the_webhook_asked_for() {
    let app = router(state());
    let hook =
        json!({"url": "https://hooks.example.com/weft", "events": ["deploy.failed", "server.offline"]});
    authed(&app, Method::POST, "/v1/hooks", Some(hook)).await;
    let (_, tested) = authed(&app, Method::POST, "/v1/hooks/whook_1/test", Some(json!({}))).await;
    assert_eq!(tested["event"], "deploy.failed");
    let named = json!({"event": "server.offline"});
    let (_, tested) = authed(&app, Method::POST, "/v1/hooks/whook_1/test", Some(named)).await;
    assert_eq!(tested["event"], "server.offline", "the one named");
    let (_, rows) = authed(&app, Method::GET, "/v1/hooks/whook_1/deliveries", None).await;
    assert_eq!((&rows[0]["event"], &rows[1]["event"]), (&json!("server.offline"), &json!("deploy.failed")));
}

/// Only the log said so: whoever repaired the receiver took its events for complete.
#[tokio::test]
async fn a_webhook_says_for_seven_days_when_an_event_was_left_out() {
    let clock = std::sync::Arc::new(ManualClock::at(1_614_265_330_000));
    let mut state = state();
    state.clock = clock.clone();
    let url = "https://hooks.example.com/full";
    let events = [WebhookEventType::DeploySucceeded];
    let id = state.hooks().create(&TeamId::first(), url, &events, true).await.unwrap().endpoint.id;
    let path = format!("/v1/hooks/{id}");
    let (app, now) = (router(state.clone()), clock.now());
    let told = async || {
        let (_, list) = authed(&app, Method::GET, "/v1/hooks", None).await;
        let (_, shown) = authed(&app, Method::GET, &path, None).await;
        let (_, updated) = authed(&app, Method::PUT, &path, Some(json!({"enabled": "on"}))).await;
        [&list[0], &shown, &updated].map(|hook| hook.get("left_out_at").cloned())
    };
    assert_eq!(told().await, [None, None, None], "absent, not null");
    state.webhooks.left_out(&TeamId::first(), &id, now).await.unwrap();
    assert_eq!(told().await, [(); 3].map(|()| Some(json!(now.as_millis()))));
    clock.advance(LEFT_OUT_TOLD_FOR + std::time::Duration::from_secs(1));
    assert_eq!(told().await, [None, None, None], "it was more than seven days ago");
}
