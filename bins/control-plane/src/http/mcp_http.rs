//! MCP over Streamable HTTP (decisions 0161 and 0213): authenticated `/v1/mcp` (every contract operation;
//! 401 on connect for OAuth 2.1 discovery) and unauthenticated `/v1/mcp/keyless` (stateless calculators).
//! Authenticated calls go through this control plane's API in process; keyless calls POST to `/api/tools/*`
//! with PostHog `source: mcp-keyless`, forwarding the caller's IP and User-Agent for rate limits.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method as HttpMethod, Request, StatusCode, header};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::post;
use serde_json::{Map, Value};
use tower::ServiceExt;
use weft_contracts::keyless_mcp::KeylessTool;
use weft_contracts::mcp::{self, PROTOCOL_VERSIONS, Step, Surface};
use weft_contracts::{ApiError, ErrorCode, IDEMPOTENCY_KEY_HEADER, Method, Operation};

use super::Failure;
use super::auth::{bearer, by_token, from_here, unauthorized};
use super::oauth::{MCP_KEYLESS_PATH, MCP_PATH, resource_metadata_for};
use crate::state::{AppState, Stores};

/// The largest answer of the API a tool call reads: a project's whole log page is the longest.
const LARGEST_ANSWER: usize = 16 << 20;
/// The header a client names the MCP version it speaks in, after `initialize`.
const PROTOCOL_HEADER: &str = "mcp-protocol-version";
/// How keyless tools tag PostHog and the JSON body (`X-Weft-Tool-Source`).
const MCP_KEYLESS_SOURCE: &str = "mcp-keyless";

/// `/v1/mcp` (auth) and `/v1/mcp/keyless` (no token): authenticated calls go to `api`, keyless to `tools`.
pub(super) fn routes<S: Stores>(api: Router, tools: Router) -> Router<AppState<S>> {
    let auth = move |State(state): State<AppState<S>>, headers: HeaderMap, body: String| {
        let api = api.clone();
        async move { serve_auth(&state, api, &headers, &body).await }
    };
    let keyless = move |State(state): State<AppState<S>>, headers: HeaderMap, body: String| {
        let tools = tools.clone();
        async move { serve_keyless(&state, tools, &headers, &body).await }
    };
    Router::new().route(MCP_PATH, post(auth)).route(MCP_KEYLESS_PATH, post(keyless))
}

/// 401, with where a client reads how to sign in (RFC 9728), and `invalid_token` when it sent one that did not work.
fn sign_in_first<S: Stores>(state: &AppState<S>, headers: &HeaderMap, sent_one: bool) -> Response {
    let error = if sent_one { "error=\"invalid_token\", " } else { "" };
    let challenge = format!("Bearer {error}resource_metadata=\"{}\"", resource_metadata_for(state, headers));
    let mut response = unauthorized();
    if let Ok(value) = HeaderValue::from_str(&challenge) {
        response.headers_mut().insert(header::WWW_AUTHENTICATE, value);
    }
    response
}

fn origin_allowed<S: Stores>(state: &AppState<S>, headers: &HeaderMap) -> bool {
    if !headers.contains_key(header::ORIGIN) {
        return true;
    }
    if from_here(headers, &state.public_url) {
        return true;
    }
    state.mcp_url.as_deref().is_some_and(|url| from_here(headers, url))
}

fn protocol_ok(headers: &HeaderMap) -> Result<(), Response> {
    let version = headers.get(PROTOCOL_HEADER).map(|v| v.to_str().unwrap_or_default());
    if version.is_some_and(|v| !PROTOCOL_VERSIONS.contains(&v)) {
        let why = format!("this control plane speaks MCP {}", PROTOCOL_VERSIONS.join(", "));
        return Err(Failure::new(ErrorCode::InvalidInput, why).into_response());
    }
    Ok(())
}

async fn serve_auth<S: Stores>(
    state: &AppState<S>,
    api: Router,
    headers: &HeaderMap,
    body: &str,
) -> Response {
    if !origin_allowed(state, headers) {
        return Failure::new(ErrorCode::Forbidden, "MCP is not served to other sites' pages").into_response();
    }
    let Some(token) = bearer(headers) else {
        return sign_in_first(state, headers, false);
    };
    if let Err(refused) = by_token(state, token).await {
        return if refused.status() == StatusCode::UNAUTHORIZED {
            sign_in_first(state, headers, true)
        } else {
            refused
        };
    }
    if let Err(response) = protocol_ok(headers) {
        return response;
    }
    match mcp::step_on(body, Surface::Http) {
        Step::Answer(answer) => Json(answer).into_response(),
        Step::Notification => StatusCode::ACCEPTED.into_response(),
        Step::Call(call) => {
            let outcome = perform(api, token, call.op, &call.arguments).await;
            Json(call.finish(outcome)).into_response()
        }
        Step::Keyless(_) => {
            Failure::new(ErrorCode::InvalidInput, "keyless tools are at /v1/mcp/keyless").into_response()
        }
    }
}

async fn serve_keyless<S: Stores>(
    state: &AppState<S>,
    tools: Router,
    headers: &HeaderMap,
    body: &str,
) -> Response {
    if !origin_allowed(state, headers) {
        return Failure::new(ErrorCode::Forbidden, "MCP is not served to other sites' pages").into_response();
    }
    if let Err(response) = protocol_ok(headers) {
        return response;
    }
    match mcp::step_on(body, Surface::Keyless) {
        Step::Answer(answer) => Json(answer).into_response(),
        Step::Notification => StatusCode::ACCEPTED.into_response(),
        Step::Call(_) => sign_in_first(state, headers, false),
        Step::Keyless(call) => {
            let outcome = perform_keyless(tools, headers, call.tool, &call.arguments).await;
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
    read_api_answer(response).await
}

/// A keyless tool: POST its `/api/tools/*` path, forwarding client IP and User-Agent for rate limits.
async fn perform_keyless(
    tools: Router,
    headers: &HeaderMap,
    tool: &KeylessTool,
    arguments: &Map<String, Value>,
) -> Result<Value, ApiError> {
    let body = weft_contracts::keyless_mcp::body_from_arguments(tool, arguments)
        .map_err(|why| ApiError::new(ErrorCode::InvalidInput, why))?;
    let unexpected = |why: String| ApiError::new(ErrorCode::Internal, why);
    let mut request = Request::builder()
        .method(HttpMethod::POST)
        .uri(tool.path)
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-weft-tool-source", MCP_KEYLESS_SOURCE);
    for name in ["x-forwarded-for", "x-real-ip", "user-agent"] {
        if let Some(value) = headers.get(name) {
            request = request.header(HeaderName::from_static(name), value);
        }
    }
    let request = request
        .body(Body::from(body.to_string()))
        .map_err(|error| unexpected(format!("the keyless call could not be made: {error}")))?;
    let Ok(response) = tools.oneshot(request).await;
    read_api_answer(response).await
}

async fn read_api_answer(response: Response) -> Result<Value, ApiError> {
    let unexpected = |why: String| ApiError::new(ErrorCode::Internal, why);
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
    // API routes answer `{ code, message }`; keyless `/api/tools/*` answer `{ error, fields? }` (and
    // `{ error, code: "rate_limited" }` on 429). Prefer ApiError, then the tools envelope, else internal.
    if let Ok(error) = serde_json::from_slice::<ApiError>(&bytes) {
        return Err(error);
    }
    Err(tools_error(status, &bytes)
        .unwrap_or_else(|| unexpected(format!("the control plane answered {status}"))))
}

/// `/api/tools/*` error body → ApiError: 400 is invalid_input, 429 is rate_limited, with field details kept.
fn tools_error(status: StatusCode, bytes: &[u8]) -> Option<ApiError> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let error = value.get("error")?.as_str()?;
    let code = match status {
        StatusCode::BAD_REQUEST => ErrorCode::InvalidInput,
        StatusCode::TOO_MANY_REQUESTS => ErrorCode::RateLimited,
        _ => return None,
    };
    let message = match value.get("fields").and_then(Value::as_object) {
        Some(fields) if !fields.is_empty() => {
            let details: Vec<String> = fields
                .iter()
                .map(|(name, why)| match why.as_str() {
                    Some(text) => format!("{name}: {text}"),
                    None => format!("{name}: {why}"),
                })
                .collect();
            format!("{error} ({})", details.join("; "))
        }
        _ => error.to_owned(),
    };
    Some(ApiError::new(code, message))
}

#[cfg(test)]
#[path = "mcp_http_tests.rs"]
mod tests;
