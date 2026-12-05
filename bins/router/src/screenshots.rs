//! A preview's screenshots (decision 0084), served on its own host at `/_weft/screenshots/<token>.png` from where
//! its agent kept them, to anyone the project's firewall lets in: GitHub shows a comment's images through its own
//! proxy, which signs in to nothing. Only the deployment the host routes to has its pictures served there.

use axum::body::Body;
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use weft_contracts::{HostRoute, screenshot_file};
use weft_domain::{RevisionId, ScreenshotToken};

use crate::proxy::plain as text;
use crate::state::RouterState;

pub(crate) async fn answer(
    state: &RouterState,
    route: &HostRoute,
    token: &ScreenshotToken,
    method: &Method,
) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return text(StatusCode::METHOD_NOT_ALLOWED, "screenshots answer GET and HEAD only");
    }
    let Ok(revision) = RevisionId::parse(&route.revision) else { return missing() };
    let Ok(picture) = tokio::fs::read(state.data_dir().join(screenshot_file(&revision, token))).await else {
        return missing();
    };
    let body = if method == Method::HEAD { Body::empty() } else { Body::from(picture) };
    let mut response = (StatusCode::OK, body).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    // A screenshot never changes: its name is new for every one taken.
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=86400, immutable"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response
}

fn missing() -> Response {
    text(StatusCode::NOT_FOUND, "No such screenshot here.")
}
