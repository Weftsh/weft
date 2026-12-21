//! HTTP checks for `POST /api/tools/nextjs-dockerfile`.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use crate::http::router;
use crate::http::tests::state;

async fn post_json(body: &str) -> (StatusCode, serde_json::Value) {
    let app = router(state());
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/tools/nextjs-dockerfile")
                .header("content-type", "application/json")
                .body(Body::from(body.to_owned()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or(serde_json::json!({}));
    (status, json)
}

#[tokio::test]
async fn emits_dockerfile_with_source() {
    let (status, json) = post_json(r#"{"package_manager":"pnpm","node_major":22}"#).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["source"], "agent-api");
    let dockerfile = json["dockerfile"].as_str().unwrap();
    assert!(dockerfile.contains("node:22-alpine"));
    assert!(dockerfile.contains("pnpm"));
    assert!(json["next_config_snippet"].as_str().unwrap().contains("standalone"));
}

#[tokio::test]
async fn refuses_bad_node_with_schema_hint() {
    let (status, json) = post_json(r#"{"node_major":18}"#).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(json["schema"].is_object());
    assert!(json["fields"]["node_major"].is_string());
}

#[tokio::test]
async fn refuses_non_string_package_manager() {
    for body in [r#"{"package_manager":123}"#, r#"{"package_manager":null}"#] {
        let (status, json) = post_json(body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body} → {json}");
        assert!(json["fields"]["package_manager"].is_string(), "{body} → {json}");
    }
}
