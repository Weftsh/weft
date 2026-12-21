//! HTTP checks for `POST /api/tools/vps-size`.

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
                .uri("/api/tools/vps-size")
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
async fn sizes_a_small_next_stack() {
    let (status, json) = post_json(
        r#"{
          "framework": "next",
          "productions": 1,
          "previews": 2,
          "monthly_bandwidth_gb": 50,
          "database": "none"
        }"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["source"], "agent-api");
    assert_eq!(json["droplet"]["slug"], "s-2vcpu-4gb");
    assert_eq!(json["droplet"]["count"], 1);
    assert_eq!(json["weft"]["platform_usd"], 5.0);
    assert_eq!(json["total_usd"], 29.0);
    assert!(json["stack"]["title"].as_str().unwrap().contains("Next.js"));
}

#[tokio::test]
async fn refuses_zero_productions_with_schema_hint() {
    let (status, json) = post_json(r#"{"framework":"next","productions":0}"#).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(json["schema"].is_object());
    assert!(json["fields"]["productions"].is_string());
}

#[tokio::test]
async fn refuses_non_string_database() {
    for body in [
        r#"{"framework":"next","productions":1,"database":123}"#,
        r#"{"framework":"next","productions":1,"database":null}"#,
    ] {
        let (status, json) = post_json(body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body} → {json}");
        assert!(json["fields"]["database"].is_string(), "{body} → {json}");
    }
}

#[tokio::test]
async fn schema_hint_states_bandwidth_maximum() {
    let (status, json) =
        post_json(r#"{"framework":"next","productions":1,"monthly_bandwidth_gb":20000000}"#).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(json["schema"]["properties"]["monthly_bandwidth_gb"]["maximum"], 10_000_000);
    assert!(json["fields"]["monthly_bandwidth_gb"].as_str().unwrap().contains("10000000"));
}
