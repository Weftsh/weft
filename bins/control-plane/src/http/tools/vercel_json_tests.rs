//! HTTP checks for `POST /api/tools/vercel-json-check`.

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
                .uri("/api/tools/vercel-json-check")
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
async fn classifies_supported_mapped_and_unsupported() {
    let (status, json) = post_json(
        r#"{
          "vercel_json": {
            "rewrites": [{ "source": "/(.*)", "destination": "/" }],
            "regions": ["iad1"],
            "kv": { "store": "sessions" }
          }
        }"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["source"], "agent-api");
    let supported: Vec<&str> =
        json["supported"].as_array().unwrap().iter().map(|n| n["path"].as_str().unwrap()).collect();
    let mapped: Vec<&str> =
        json["mapped"].as_array().unwrap().iter().map(|n| n["path"].as_str().unwrap()).collect();
    let unsupported: Vec<&str> =
        json["unsupported"].as_array().unwrap().iter().map(|n| n["path"].as_str().unwrap()).collect();
    assert!(supported.contains(&"rewrites"));
    assert!(mapped.contains(&"regions"));
    assert!(unsupported.contains(&"kv"));
}

#[tokio::test]
async fn refuses_a_non_object_body_with_schema_hint() {
    let (status, json) = post_json("[]").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(json["schema"].is_object());
    assert!(json["error"].as_str().unwrap().contains("object"));
}
