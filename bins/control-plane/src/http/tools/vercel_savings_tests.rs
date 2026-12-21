//! HTTP checks for `POST /api/tools/vercel-savings`.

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
                .uri("/api/tools/vercel-savings")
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
async fn returns_weft_cheaper_than_vercel() {
    let (status, json) = post_json(
        r#"{
          "team_seats": 3,
          "monthly_bandwidth_gb": 200,
          "function_gb_hours": 40,
          "function_invocations": 2000000,
          "image_optimizations": 8000,
          "build_minutes": 120
        }"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["source"], "agent-api");
    let vercel = json["vercel"]["total_usd"].as_f64().unwrap();
    let weft = json["weft"]["total_usd"].as_f64().unwrap();
    assert!(weft < vercel, "weft {weft} should be cheaper than vercel {vercel}");
    assert!(json["savings"]["monthly_usd"].as_f64().unwrap() > 0.0);
}

#[tokio::test]
async fn refuses_zero_seats_with_schema_hint() {
    let (status, json) = post_json(r#"{"team_seats":0,"monthly_bandwidth_gb":10}"#).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(json["schema"].is_object());
    assert!(json["fields"]["team_seats"].is_string());
}

#[tokio::test]
async fn refuses_non_integer_function_invocations() {
    let (status, json) =
        post_json(r#"{"team_seats":1,"monthly_bandwidth_gb":10,"function_invocations":1.5}"#).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(json["fields"]["function_invocations"].is_string(), "{json}");
}

#[tokio::test]
async fn schema_hint_states_bandwidth_maximum() {
    let (status, json) = post_json(r#"{"team_seats":1,"monthly_bandwidth_gb":20000000}"#).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(json["schema"]["properties"]["monthly_bandwidth_gb"]["maximum"], 10_000_000);
    assert_eq!(json["schema"]["properties"]["function_invocations"]["type"], "integer");
}
