//! MCP over Streamable HTTP at `/v1/mcp` (decision 0161): every operation in the contract as a tool, as `weft mcp`
//! serves them over stdio, each call made to this control plane's own API in process with the caller's token, so
//! the token's check, an agent token's scope, idempotency, analytics and the activity log apply to it as to any
//! other request. A POST is answered with JSON; there is no session and no stream of the server's own, so a GET is
//! answered 405. A request with no token, or one that does not work, is answered 401 with where to sign in.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Method as HttpMethod, Request, StatusCode, header};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::post;
use serde_json::{Map, Value};
use tower::ServiceExt;
use weft_contracts::mcp::{self, PROTOCOL_VERSIONS, Step};
use weft_contracts::{ApiError, ErrorCode, IDEMPOTENCY_KEY_HEADER, Method, Operation};

use super::Failure;
use super::auth::{bearer, by_token, from_here, unauthorized};
use super::oauth::{MCP_PATH, resource_metadata};
use crate::state::{AppState, Stores};

/// The largest answer of the API a tool call reads: a project's whole log page is the longest.
const LARGEST_ANSWER: usize = 16 << 20;
/// The header a client names the MCP version it speaks in, after `initialize`.
const PROTOCOL_HEADER: &str = "mcp-protocol-version";

/// `/v1/mcp`, whose calls go to `api`: the API's routes, behind their own token check and layers.
pub(super) fn routes<S: Stores>(api: Router) -> Router<AppState<S>> {
    let serve = move |State(state): State<AppState<S>>, headers: HeaderMap, body: String| {
        let api = api.clone();
        async move { serve(&state, api, &headers, &body).await }
    };
    Router::new().route(MCP_PATH, post(serve))
}

/// 401, with where a client reads how to sign in (RFC 9728), and `invalid_token` when it sent one that did not work.
fn sign_in_first<S: Stores>(state: &AppState<S>, sent_one: bool) -> Response {
    let error = if sent_one { "error=\"invalid_token\", " } else { "" };
    let challenge = format!("Bearer {error}resource_metadata=\"{}\"", resource_metadata(state));
    let mut response = unauthorized();
    if let Ok(value) = HeaderValue::from_str(&challenge) {
        response.headers_mut().insert(header::WWW_AUTHENTICATE, value);
    }
    response
}

async fn serve<S: Stores>(state: &AppState<S>, api: Router, headers: &HeaderMap, body: &str) -> Response {
    // Another site's page is told nothing, before anything else (MCP's guard against DNS rebinding).
    if headers.contains_key(header::ORIGIN) && !from_here(headers, &state.public_url) {
        let why = "MCP is not served to other sites' pages";
        return Failure::new(ErrorCode::Forbidden, why).into_response();
    }
    // A bearer token alone: a browser's session cookie never reaches MCP, so no page can drive it.
    let Some(token) = bearer(headers) else { return sign_in_first(state, false) };
    match by_token(state, token).await {
        Ok(_) => {}
        Err(refused) if refused.status() == StatusCode::UNAUTHORIZED => return sign_in_first(state, true),
        Err(refused) => return refused,
    }
    let version = headers.get(PROTOCOL_HEADER).map(|v| v.to_str().unwrap_or_default());
    if version.is_some_and(|v| !PROTOCOL_VERSIONS.contains(&v)) {
        let why = format!("this control plane speaks MCP {}", PROTOCOL_VERSIONS.join(", "));
        return Failure::new(ErrorCode::InvalidInput, why).into_response();
    }
    match mcp::step(body) {
        Step::Answer(answer) => Json(answer).into_response(),
        Step::Notification => StatusCode::ACCEPTED.into_response(),
        Step::Call(call) => {
            let outcome = perform(api, token, call.op, &call.arguments).await;
            Json(call.finish(outcome)).into_response()
        }
    }
}

/// `op` with `arguments`, asked of the API in process with the caller's token, as the CLI asks it over HTTP.
async fn perform(
    api: Router,
    token: &str,
    op: &Operation,
    arguments: &Map<String, Value>,
) -> Result<Value, ApiError> {
    let asked = mcp::request_of(op, arguments);
    let method = match asked.method {
        Method::Get => HttpMethod::GET,
        Method::Post => HttpMethod::POST,
        Method::Put => HttpMethod::PUT,
        Method::Delete => HttpMethod::DELETE,
    };
    let mut request = Request::builder()
        .method(method)
        .uri(&asked.path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    if let Some(key) = &asked.idempotency_key {
        request = request.header(IDEMPOTENCY_KEY_HEADER, key);
    }
    let body = match &asked.body {
        Some(body) => {
            request = request.header(header::CONTENT_TYPE, "application/json");
            Body::from(body.to_string())
        }
        None => Body::empty(),
    };
    let unexpected = |why: String| ApiError::new(ErrorCode::Internal, why);
    let request =
        request.body(body).map_err(|error| unexpected(format!("the call could not be made: {error}")))?;
    let Ok(response) = api.oneshot(request).await;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), LARGEST_ANSWER)
        .await
        .map_err(|error| unexpected(format!("the answer could not be read: {error}")))?;
    if status.is_success() {
        return if bytes.is_empty() {
            Ok(Value::Null)
        } else {
            serde_json::from_slice(&bytes)
                .map_err(|error| unexpected(format!("the answer is not JSON: {error}")))
        };
    }
    Err(serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| unexpected(format!("the control plane answered {status}"))))
}

#[cfg(test)]
#[path = "mcp_http_tests.rs"]
mod tests;
