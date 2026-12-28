//! HTTP checks for `POST /api/tools/domain-check`.

use std::sync::atomic::Ordering;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use crate::http::router;
use crate::http::tests::state;

/// `body` posted to a control plane that publishes its names in DNS, or to one that does not.
async fn post_json(body: &str, published: bool) -> (StatusCode, serde_json::Value) {
    let state = state();
    state.names_published.store(published, Ordering::Relaxed);
    let app = router(state);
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
    let (status, json) = post_json(r#"{"domain":"www.acme.io"}"#, true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["source"], "agent-api");
    assert_eq!(json["recommended"]["dns"]["type"], "CNAME");
    assert_eq!(json["looked_up"], false);
    assert!(json["recommended"]["caa"].as_array().unwrap().iter().any(|c| c["value"] == "letsencrypt.org"));
}

#[tokio::test]
async fn a_reserved_name_is_served_over_http_only_and_gets_no_caa() {
    let (status, json) = post_json(r#"{"domain":"www.shop.example"}"#, true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["can_have_public_certificate"], false);
    assert_eq!(json["recommended"]["dns"]["type"], "CNAME");
    assert_eq!(json["recommended"]["caa"], serde_json::json!([]));
    assert_eq!(
        json["https"],
        "No public authority issues certificates for this name: its ending is reserved for tests and local networks. Weft serves it over HTTP only. This tool never connects to your host."
    );
}

#[tokio::test]
async fn refuses_missing_domain_with_schema_hint() {
    let (status, json) = post_json(r#"{}"#, true).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(json["schema"].is_object());
    assert!(json["fields"]["domain"].is_string());
}

#[tokio::test]
async fn follows_the_domains_this_control_plane_is_set_to() {
    let (status, json) = post_json(r#"{"domain":"www.acme.io"}"#, true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["recommended"]["dns"]["value"], "<project>-<scope>.weft.test");
    for name in ["shop-r7yy2576.weft.test", "main--shop-r7yy2576.preview.test"] {
        let (status, json) = post_json(&format!(r#"{{"domain":"{name}"}}"#), true).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{name}");
        let why = format!("{name} is one of Weft's own domains: projects get those by name");
        assert_eq!((&json["error"], &json["fields"]["domain"]), (&why.clone().into(), &why.into()));
    }
}

#[tokio::test]
async fn points_a_subdomain_at_the_server_where_names_are_not_published() {
    let (status, json) = post_json(r#"{"domain":"www.acme.io"}"#, false).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["apex"], false);
    let dns = &json["recommended"]["dns"];
    assert_eq!((&dns["type"], &dns["value"]), (&"A".into(), &"<server-public-ip>".into()));
}
