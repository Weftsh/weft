use axum::body::Body;
use axum::http::{Method, Request};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::{ManualClock, MemoryProjects, SequentialIds};
use weft_contracts::{OPERATIONS, Operation};

use super::*;
use crate::config::Config;

const TOKEN: &str = "test-token-test-token-test-token-0";

fn app() -> Router {
    let config = Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        platform_domain: "weft.test".to_owned(),
        token: TOKEN.to_owned(),
    };
    router(AppState::new(
        MemoryProjects::default(),
        SequentialIds::default(),
        ManualClock::at(1_000),
        &config,
    ))
}

async fn call(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
    token: Option<&str>,
) -> (StatusCode, Value) {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let body = match body {
        Some(json) => {
            request = request.header(header::CONTENT_TYPE, "application/json");
            Body::from(json.to_string())
        }
        None => Body::empty(),
    };
    let response = app.clone().oneshot(request.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn authed(app: &Router, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
    call(app, method, path, body, Some(TOKEN)).await
}

#[tokio::test]
async fn creates_a_project_and_serves_it_back() {
    let app = app();
    let (status, created) =
        authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "Acme/Shop"}))).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        created,
        json!({"id": "prj_1", "name": "shop", "repo": "acme/shop", "url": "https://shop.weft.test", "created_at": 1000})
    );
    assert_eq!(authed(&app, Method::GET, "/v1/projects/shop", None).await, (StatusCode::OK, created.clone()));
    assert_eq!(authed(&app, Method::GET, "/v1/projects", None).await, (StatusCode::OK, json!([created])));
}

#[tokio::test]
async fn answers_mistakes_with_a_code_and_a_message() {
    let app = app();
    let (status, body) =
        authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "My Shop", "repo": "a/b"}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_input");

    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "a/b"}))).await;
    let (status, body) =
        authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "a/c"}))).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("conflict")));

    let (status, body) = authed(&app, Method::GET, "/v1/projects/nope", None).await;
    assert_eq!((status, body["message"].as_str()), (StatusCode::NOT_FOUND, Some("no project called nope")));

    let (status, body) = authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop"}))).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_input")));
}

#[tokio::test]
async fn refuses_every_operation_without_the_token() {
    let app = app();
    for op in OPERATIONS {
        for token in [None, Some("wrong-token")] {
            let (status, body) = call(&app, method(op), &path(op), Some(json!({})), token).await;
            assert_eq!(
                (status, body["code"].as_str()),
                (StatusCode::UNAUTHORIZED, Some("unauthorized")),
                "{}",
                op.id
            );
        }
    }
    assert_eq!(call(&app, Method::GET, "/healthz", None, None).await.0, StatusCode::OK);
}

/// API parity: every operation in the contract is routed here. A route that does not exist answers with
/// axum's empty 404 or a 405; a routed one answers with JSON.
#[tokio::test]
async fn serves_every_operation_in_the_contract() {
    let app = app();
    for op in OPERATIONS {
        let (status, body) = authed(&app, method(op), &path(op), Some(json!({}))).await;
        assert_ne!(status, StatusCode::METHOD_NOT_ALLOWED, "{} is not routed", op.id);
        assert!(!body.is_null(), "{} answered {status} without a JSON body: not routed", op.id);
    }
}

fn method(op: &Operation) -> Method {
    match op.method {
        weft_contracts::Method::Get => Method::GET,
        weft_contracts::Method::Post => Method::POST,
    }
}

fn path(op: &Operation) -> String {
    op.path.replace("{name}", "parity-probe")
}

#[test]
fn compares_tokens_without_short_circuiting_on_length_alone() {
    assert!(same(b"abc", b"abc"));
    assert!(!same(b"abc", b"abd"));
    assert!(!same(b"abc", b"abcd"));
}
