//! HTTP checks for `POST /api/tools/domain-check`.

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
                .uri("/api/tools/domain-check")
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
async fn advises_cname_for_subdomain() {
    let (status, json) = post_json(r#"{"domain":"www.shop.example"}"#).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["source"], "agent-api");
    assert_eq!(json["recommended"]["dns"]["type"], "CNAME");
    assert_eq!(json["looked_up"], false);
    assert!(json["recommended"]["caa"].as_array().unwrap().iter().any(|c| c["value"] == "letsencrypt.org"));
}

#[tokio::test]
async fn refuses_missing_domain_with_schema_hint() {
    let (status, json) = post_json(r#"{}"#).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(json["schema"].is_object());
    assert!(json["fields"]["domain"].is_string());
}
