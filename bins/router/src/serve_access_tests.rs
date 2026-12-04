//! The access log (decision 0059), through the whole router: each decision on a protected host is counted by the
//! minute for its person or credential and address, written beside the agent once the minute ends, and never with
//! a path, which may carry a token.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{ConnectInfo, Request};
use axum::http::StatusCode;
use tower::ServiceExt;
use weft_adapter_crypto::{Ed25519Signer, RandomTokens};
use weft_adapter_fakes::ManualClock;
use weft_contracts::AgentLogLine;
use weft_ports::Tokens;

use super::identity_tests::{NOW, PREVIEW, PRODUCTION, data, session};
use crate::{RouterState, router};

/// Asks `host` for `path` from `from`, with `headers`: the status it answered.
async fn ask(
    state: &Arc<RouterState>,
    host: &str,
    path: &str,
    from: &str,
    headers: &[(&str, &str)],
) -> StatusCode {
    let mut request = Request::builder().uri(path).header("host", host);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(axum::body::Body::empty()).unwrap();
    request.extensions_mut().insert(ConnectInfo(SocketAddr::new(from.parse().unwrap(), 50_000)));
    router(Arc::clone(state)).oneshot(request).await.unwrap().status()
}

/// The lines written for the minute that started at `minute`.
fn written(state: &RouterState, minute: u64) -> Vec<String> {
    let path = state.data_dir().join("access").join(format!("{minute}.json"));
    let lines: Vec<AgentLogLine> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(lines.iter().all(|l| l.process == "access" && l.project == "prj_shop" && l.revision == "rev_1"));
    let mut texts: Vec<String> = lines.into_iter().map(|l| l.text).collect();
    texts.sort();
    texts
}

#[tokio::test]
async fn writes_who_was_let_in_and_who_was_not_once_the_minute_ends() {
    let (signer, bypass) = (Ed25519Signer::ephemeral(), RandomTokens.issue());
    let dir = data(&signer, &bypass).await;
    let clock = Arc::new(ManualClock::at(NOW + 5_000));
    let state = Arc::new(RouterState::new(dir.path()).with_clock(Arc::clone(&clock)));
    let (octocat, monalisa) = (session(&signer, "octocat"), session(&signer, "monalisa"));
    let home = "203.0.113.9";
    for path in ["/", "/app.js", "/?token=wst_secret"] {
        assert_eq!(ask(&state, PREVIEW, path, home, &[("cookie", &octocat)]).await, StatusCode::OK);
    }
    let refused = ask(&state, PREVIEW, "/private?key=hunter", home, &[("cookie", &monalisa)]).await;
    assert_eq!(refused, StatusCode::FORBIDDEN, "monalisa is not on the team");
    let browser = ask(&state, PREVIEW, "/", "198.51.100.4", &[("accept", "text/html")]).await;
    assert_eq!(browser, StatusCode::SEE_OTHER);
    assert_eq!(ask(&state, PREVIEW, "/api", "198.51.100.4", &[]).await, StatusCode::UNAUTHORIZED);
    let wrong = [("x-weft-protection-bypass", "wbt_not_ours")];
    assert_eq!(ask(&state, PREVIEW, "/api", "198.51.100.4", &wrong).await, StatusCode::UNAUTHORIZED);
    let right = [("x-weft-protection-bypass", bypass.as_str())];
    assert_eq!(ask(&state, PREVIEW, "/api", "192.0.2.1", &right).await, StatusCode::OK);
    assert_eq!(ask(&state, PRODUCTION, "/", home, &[]).await, StatusCode::OK, "production asks nobody");

    state.report_load(NOW + 59_000).unwrap();
    assert!(!dir.path().join("access").join(format!("{NOW}.json")).exists(), "the minute has not ended");
    clock.advance(Duration::from_secs(60));
    state.report_load(NOW + 65_000).unwrap();
    let texts = written(&state, NOW);
    assert_eq!(
        texts,
        [
            "allowed a bypass token from 192.0.2.1 at x--shop.preview.test: 1 request",
            "allowed octocat (GitHub) from 203.0.113.9 at x--shop.preview.test: 3 requests",
            "refused a bypass token that does not work from 198.51.100.4 at x--shop.preview.test: 1 request",
            "refused a request with no session or token from 198.51.100.4 at x--shop.preview.test: 1 request",
            "refused monalisa (GitHub) from 203.0.113.9 at x--shop.preview.test: 1 request",
            "sent a browser to sign in from 198.51.100.4 at x--shop.preview.test: 1 request",
        ]
    );
    assert!(!texts.iter().any(|t| t.contains("wst_secret") || t.contains("hunter") || t.contains("/api")));
    assert!(!texts.iter().any(|t| t.contains(PRODUCTION)), "a host that asks nobody decides nothing");
}
