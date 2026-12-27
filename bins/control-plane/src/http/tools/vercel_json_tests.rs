//! HTTP checks for `POST /api/tools/vercel-json-check`.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;
use weft_adapter_fakes::RecordingAnalytics;

use crate::http::router;
use crate::http::tests::state;

async fn post_json(body: &str) -> (StatusCode, serde_json::Value) {
    post_counted(body, RecordingAnalytics::default()).await
}

async fn post_counted(body: &str, analytics: RecordingAnalytics) -> (StatusCode, serde_json::Value) {
    ask(router(state().with_analytics(analytics)), body).await
}

async fn ask(app: axum::Router, body: &str) -> (StatusCode, serde_json::Value) {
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

/// On the one thread of this test, as on each of the server's: a file read there would be done before anything else ran.
#[tokio::test]
async fn others_are_answered_while_a_file_is_checked() {
    let slow = r#"{ "redirects": [{ "source": "/(\\w{100})", "destination": "/" }] }"#;
    let asked = tokio::spawn(post_json(slow));
    tokio::task::yield_now().await;
    assert!(!asked.is_finished(), "the thread was held until the file was read");
    let (status, json) = asked.await.unwrap();
    assert_eq!((status, &json["grade"]), (StatusCode::OK, &serde_json::json!("A")));
}

#[tokio::test(start_paused = true)]
async fn a_file_waits_for_its_turn_and_is_told_when_none_comes() {
    let state = state();
    let app = router(state.clone());
    let turns = state.visitors.checks.clone().try_acquire_many_owned(2).unwrap();
    assert_eq!(state.visitors.checks.available_permits(), 0, "two files at once");
    let (status, json) = ask(app.clone(), r#"{ "cleanUrls": true }"#).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(json["error"].as_str().unwrap().contains("Try again"), "{json}");
    drop(turns);
    assert_eq!(ask(app, r#"{ "cleanUrls": true }"#).await.0, StatusCode::OK);
}

/// weft.sh/privacy says that of this check PostHog is sent the names of settings Weft does not support, and no domain
/// and no file. A visitor's own names can stand wherever a setting's name can.
#[tokio::test]
async fn counts_the_names_of_settings_and_never_a_file_or_a_domain() {
    let theirs = [
        "functions.api/acme-corp-billing.ts.runtime",
        "functions.api/acme-corp-*.js.includeFiles",
        "functions.api/acme-corp-old.py",
        "functions.api/a.ts.acme-corp.json",
        "shop.acme-corp.com",
        "acme-corp",
        "src/acme-corp.ts",
        "ACME_CORP_KEY",
        "images.cdn.acme-corp.com",
        "images.remotePatterns[0].img.acme-corp.com",
        "git.acme-corp/main",
        "build.acme-corp.json",
    ];
    let body = serde_json::json!({ "vercel_json": {
        "kv": 1,
        "shop.acme-corp.com": 1,
        "acme-corp": 1,
        "src/acme-corp.ts": 1,
        "ACME_CORP_KEY": 1,
        "functions": {
            "api/acme-corp-billing.ts": { "runtime": "@vercel/node@3" },
            "api/acme-corp-*.js": { "runtime": "edge", "includeFiles": "acme-corp/**" },
            "api/acme-corp-old.py": "acme-corp",
            "api/a.ts": { "acme-corp.json": 1 },
        },
        "images": {
            "loader": "acme-corp",
            "cdn.acme-corp.com": 1,
            "remotePatterns": [{ "hostname": "acme-corp.com", "img.acme-corp.com": 1, "scheme": "https" }],
        },
        "git": { "acme-corp/main": 1, "autoAlias": 1 },
        "build": { "acme-corp.json": 1, "image": "acme-corp" },
    }});
    let analytics = RecordingAnalytics::default();
    let (status, answer) = post_counted(&body.to_string(), analytics.clone()).await;
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    assert_eq!(status, StatusCode::OK);

    let told: Vec<&str> =
        answer["unsupported"].as_array().unwrap().iter().map(|n| n["path"].as_str().unwrap()).collect();
    for path in theirs {
        assert!(told.contains(&path), "the visitor is told of `{path}` in full: {told:?}");
    }
    let sent = analytics.captured();
    assert!(!format!("{sent:?}").to_lowercase().contains("acme"), "{sent:?}");
    let names: Vec<&str> = sent
        .iter()
        .filter_map(|event| event.properties.get("unsupported_paths"))
        .map(weft_domain::Property::as_str)
        .collect();
    let settings = serde_json::json!([
        "build.image",
        "functions.*",
        "functions.*.includeFiles",
        "functions.*.runtime",
        "git.autoAlias",
        "images.loader",
        "images.remotePatterns.scheme",
        "kv",
    ]);
    assert_eq!(names, [settings.to_string()]);
}
