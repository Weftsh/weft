//! Whose use of a keyless tool is counted (decisions 0028, 0211).

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;
use weft_adapter_fakes::RecordingAnalytics;

use crate::http::router;
use crate::http::tests::state;

/// Every tool, with a body it answers 200. The `vercel.json` has a key Weft does not take, which is an event of its own.
const TOOLS: [(&str, &str); 5] = [
    (super::VERCEL_JSON_CHECK, r#"{"vercel_json":{"regions":["iad1"],"no_such_key":1}}"#),
    (super::VERCEL_SAVINGS, r#"{"team_seats":2,"monthly_bandwidth_gb":100}"#),
    (super::VPS_SIZE, r#"{"framework":"next","productions":1}"#),
    (super::DOMAIN_CHECK, r#"{"domain":"example.com"}"#),
    (super::NEXTJS_DOCKERFILE, "{}"),
];

/// Asks the tool at `path` as `source`: what it says the source was, and how many events that made.
async fn asked_by(source: &str, path: &str, body: &'static str) -> (String, usize) {
    let analytics = RecordingAnalytics::default();
    let response = router(state().with_analytics(analytics.clone()))
        .oneshot(
            Request::post(path)
                .header("content-type", "application/json")
                .header("x-weft-tool-source", source)
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(status, StatusCode::OK, "{path}: {}", String::from_utf8_lossy(&bytes));
    let answer: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    (answer["source"].as_str().unwrap().to_owned(), analytics.captured().len())
}

/// Four of the tools calculate as their page opens, so the look at what a deploy put live
/// (`web/site/tests/live.mjs`) asks them too: eight uses nobody made, after every deploy.
#[tokio::test]
async fn answers_the_look_at_what_is_deployed_and_counts_only_visitors_and_agents() {
    for (path, body) in TOOLS {
        for source in ["web-widget", "agent-api", "mcp-keyless"] {
            let (named, events) = asked_by(source, path, body).await;
            assert_eq!(named, source, "{path}");
            assert!(events > 0, "{path} asked by {source} is not counted");
        }
        assert_eq!(asked_by("live-look", path, body).await, ("live-look".to_owned(), 0), "{path}");
    }
}
