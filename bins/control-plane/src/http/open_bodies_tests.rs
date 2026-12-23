//! No route keeps a large body for somebody it does not know: every path the router serves, whichever module adds it,
//! is sent 1 MB with no credential, and either never reads it or refuses it with 413. The paths are the router's own
//! word for what it serves, so a new route is held to this without being listed anywhere.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::body::{Body, Bytes};
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::{BodyExt, Full};
use tower::ServiceExt;

use super::tests::state;
use crate::http::{Router, router};

/// Larger than anything a stranger honestly sends, and smaller than axum's own limit of 2 MB.
const LARGE: usize = 1 << 20;

/// Routes whose only credential is a signature over the whole body, which is checked before the body is parsed: they
/// have to read all of it first, up to axum's own limit.
const SIGNED_BODIES: [&str; 2] = ["/v1/webhooks/github", "/v1/webhooks/stripe"];

/// Every path `app` serves, as its `Debug` lists them, with each `{placeholder}` filled in.
pub(super) fn paths(app: &Router) -> Vec<String> {
    let listed = format!("{app:?}");
    let paths = listed.split('"').filter(|text| text.starts_with('/'));
    paths.map(|path| path.replace(['{', '}'], "")).collect()
}

/// What `app` answers to `body` sent to `path` with no credential, and whether it read any of it.
async fn sent(app: &Router, method: Method, path: &str, kind: &str, body: Bytes) -> (StatusCode, bool) {
    let read = Arc::new(AtomicBool::new(false));
    let seen = read.clone();
    let body = Full::new(body).map_frame(move |frame| {
        seen.store(true, Ordering::Relaxed);
        frame
    });
    let request = Request::builder().method(method).uri(path).header(header::CONTENT_TYPE, kind);
    let answered = app.clone().oneshot(request.body(Body::new(body)).unwrap()).await.unwrap();
    (answered.status(), read.load(Ordering::Relaxed))
}

#[tokio::test]
async fn no_route_keeps_a_large_body_for_somebody_it_does_not_know() {
    let mut state = state();
    state.open_sign_up = true;
    let app = router(state);
    let paths = paths(&app);
    assert!(paths.len() > 100, "the router's Debug no longer lists its paths: {paths:?}");
    let large = Bytes::from(vec![b' '; LARGE]);
    let mut kept = Vec::new();
    for path in paths.iter().filter(|path| !SIGNED_BODIES.contains(&path.as_str())) {
        for method in [Method::POST, Method::PUT, Method::DELETE] {
            for kind in ["application/json", "application/x-www-form-urlencoded"] {
                let (status, read) = sent(&app, method.clone(), path, kind, large.clone()).await;
                if read && status != StatusCode::PAYLOAD_TOO_LARGE {
                    kept.push(format!("{method} {path} read 1 MB of {kind} from a stranger: {status}"));
                }
            }
        }
    }
    assert!(kept.is_empty(), "{}", kept.join("\n"));
}
