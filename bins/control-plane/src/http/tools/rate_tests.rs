//! Each visitor of the keyless tools held to a rate by where they are, whatever they say of it.

use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::HeaderMap;
use tower::ServiceExt;

use super::*;
use crate::http::router;
use crate::http::tests::state;
use crate::visitors::trusted_proxies;

const TOOLS: [&str; 5] = [VERCEL_JSON_CHECK, VERCEL_SAVINGS, VPS_SIZE, DOMAIN_CHECK, NEXTJS_DOCKERFILE];

/// Asks `tool` from `peer`, forwarded for `forwarded`.
async fn ask(
    app: &Router,
    method: Method,
    tool: &str,
    peer: &str,
    forwarded: &str,
) -> (StatusCode, HeaderMap) {
    let request = Request::builder()
        .method(method)
        .uri(tool)
        .header("x-forwarded-for", forwarded)
        .header("x-real-ip", forwarded)
        .extension(ConnectInfo(SocketAddr::new(peer.parse().unwrap(), 40_000)))
        .body(Body::from("{}"))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    (response.status(), response.headers().clone())
}

#[tokio::test]
async fn a_visitor_who_makes_up_another_address_each_time_is_held_to_one_rate() {
    let app = router(state());
    for tool in TOOLS {
        for n in 0..A_MINUTE {
            let (status, headers) =
                ask(&app, Method::POST, tool, "203.0.113.7", &format!("198.51.100.{n}")).await;
            assert_ne!(status, StatusCode::TOO_MANY_REQUESTS, "{tool}: {n}");
            assert_eq!(headers["x-ratelimit-remaining"], (A_MINUTE - 1 - n).to_string().as_str(), "{tool}");
        }
        let (status, headers) = ask(&app, Method::POST, tool, "203.0.113.7", "198.51.100.200").await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{tool}");
        assert_eq!(
            (&headers["retry-after"], &headers["x-ratelimit-limit"]),
            (&"2".parse().unwrap(), &"30".parse().unwrap())
        );
        assert_eq!(headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*", "a page may read why");
        assert_eq!(ask(&app, Method::OPTIONS, tool, "203.0.113.7", "").await.0, StatusCode::NO_CONTENT);
        let (other, _) = ask(&app, Method::POST, tool, "203.0.113.8", "198.51.100.200").await;
        assert_ne!(other, StatusCode::TOO_MANY_REQUESTS, "{tool}: another visitor is not held back by it");
    }
}

#[tokio::test]
async fn behind_a_proxy_the_operator_named_each_visitor_it_names_has_a_rate_of_their_own() {
    let proxies = trusted_proxies(|_| Some("127.0.0.1".to_owned())).unwrap();
    let app = router(state().with_trusted_proxies(proxies));
    for _ in 0..A_MINUTE {
        ask(&app, Method::POST, VPS_SIZE, "127.0.0.1", "198.51.100.4").await;
    }
    let held = |forwarded: &'static str| ask(&app, Method::POST, VPS_SIZE, "127.0.0.1", forwarded);
    assert_eq!(held("198.51.100.4").await.0, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        held("203.0.113.9, 198.51.100.4").await.0,
        StatusCode::TOO_MANY_REQUESTS,
        "what it said itself"
    );
    assert_ne!(held("198.51.100.5").await.0, StatusCode::TOO_MANY_REQUESTS);
}
