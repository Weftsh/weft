//! Each caller of `/v1/mcp/keyless` held to a rate by where they are, whatever they say of it: of every message, and of
//! each tool.

use std::net::SocketAddr;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use serde_json::json;
use tower::ServiceExt;

use super::super::oauth::tests::Answer;
use super::tests::{hello, said};
use crate::http::router;
use crate::http::tests::state;
use crate::visitors::trusted_proxies;

/// `/v1/mcp/keyless` asked `body` from `peer`, saying it is `claimed`.
async fn keyless_from(app: &Router, peer: &str, claimed: &str, body: String) -> Answer {
    let request = Request::post("/v1/mcp/keyless")
        .header("x-forwarded-for", claimed)
        .header("x-real-ip", claimed)
        .extension(ConnectInfo(SocketAddr::new(peer.parse().unwrap(), 40_000)))
        .body(Body::from(body))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    Answer { status, headers, body: String::from_utf8(bytes.to_vec()).unwrap() }
}

/// Whether a tool refused `peer`, saying it is `claimed`, for its rate, and says so. MCP wraps the 429 as `isError`.
async fn limited(app: &Router, peer: &str, claimed: &str) -> bool {
    let savings = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "vercel_savings", "arguments": {"team_seats": 1, "monthly_bandwidth_gb": 10}}
    });
    let answered = keyless_from(app, peer, claimed, savings.to_string()).await;
    assert_eq!(answered.status, StatusCode::OK, "a tool's refusal is its answer: {}", answered.body);
    let (said, failed) = said(&answered);
    if failed {
        assert!(said.starts_with("`vercel_savings` is called too often: try again in "), "{said}");
        assert!(said.ends_with(" (rate_limited)"), "{said}");
    }
    failed
}

/// Thirty a minute for each tool, whatever a visitor says of where they are; and one visitor's are not another's.
#[tokio::test]
async fn a_made_up_forwarded_address_gets_no_bucket_of_its_own() {
    let app = router(state());
    for n in 0..30 {
        assert!(!limited(&app, "203.0.113.10", &format!("198.51.100.{n}")).await, "{n}");
    }
    assert!(limited(&app, "203.0.113.10", "198.51.100.200").await);
    assert!(
        !limited(&app, "203.0.113.20", "198.51.100.200").await,
        "another visitor has a rate of their own"
    );
}

/// Behind the proxy the operator named, the visitors it names are told apart on this path as on the tools' own.
#[tokio::test]
async fn each_visitor_a_trusted_proxy_names_has_a_keyless_rate_of_their_own() {
    let proxies = trusted_proxies(|_| Some("127.0.0.1".to_owned())).unwrap();
    let app = router(state().with_trusted_proxies(proxies));
    for _ in 0..30 {
        assert!(!limited(&app, "127.0.0.1", "203.0.113.10").await);
    }
    assert!(limited(&app, "127.0.0.1", "203.0.113.10").await);
    assert!(!limited(&app, "127.0.0.1", "203.0.113.20").await);
}

#[tokio::test]
async fn every_keyless_message_is_counted_whatever_it_says() {
    let app = router(state());
    // Not a message at all, which no tool ever counted.
    let mut answered = 0;
    let refused = loop {
        let claimed = format!("198.51.100.{}", answered % 250);
        let said = keyless_from(&app, "203.0.113.30", &claimed, "{".to_owned()).await;
        if said.status != StatusCode::OK || answered == 2_000 {
            break said;
        }
        answered += 1;
    };
    // A few more on a slow machine, as one comes back every fifth of a second.
    assert!(answered >= 300, "{answered}");
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS, "after {answered}: {}", refused.body);
    assert!(refused.body.contains("rate_limited"), "{}", refused.body);
    assert_eq!(refused.headers[header::RETRY_AFTER], "1");
    let other = keyless_from(&app, "203.0.113.31", "", hello().to_string()).await;
    assert_eq!(other.status, StatusCode::OK, "another address keeps its own: {}", other.body);
}
