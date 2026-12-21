//! MCP over Streamable HTTP at `/v1/mcp` (decisions 0161 and 0208): every operation in the contract as a tool,
//! plus keyless calculators without a token. Authenticated calls go through this control plane's API in process;
//! keyless calls POST to `/api/tools/*` with PostHog `source: mcp-keyless`. A POST is answered with JSON; there is
//! no session and no stream of the server's own, so a GET is answered 405.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Method as HttpMethod, Request, StatusCode, header};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::post;
use serde_json::{Map, Value, json};
use tower::ServiceExt;
use weft_contracts::keyless_mcp::KeylessTool;
use weft_contracts::mcp::{self, PROTOCOL_VERSIONS, Step, Surface};
use weft_contracts::{ApiError, ErrorCode, IDEMPOTENCY_KEY_HEADER, Method, Operation};

use super::Failure;
use super::auth::{bearer, by_token, from_here, unauthorized};
use super::oauth::{MCP_PATH, resource_metadata_for};
use crate::state::{AppState, Stores};

/// The largest answer of the API a tool call reads: a project's whole log page is the longest.
const LARGEST_ANSWER: usize = 16 << 20;
/// The header a client names the MCP version it speaks in, after `initialize`.
const PROTOCOL_HEADER: &str = "mcp-protocol-version";
/// How keyless tools tag PostHog and the JSON body (`X-Weft-Tool-Source`).
const MCP_KEYLESS_SOURCE: &str = "mcp-keyless";

/// `/v1/mcp`, whose authenticated calls go to `api` and whose keyless calls go to `tools`.
pub(super) fn routes<S: Stores>(api: Router, tools: Router) -> Router<AppState<S>> {
    let serve = move |State(state): State<AppState<S>>, headers: HeaderMap, body: String| {
        let api = api.clone();
        let tools = tools.clone();
        async move { serve(&state, api, tools, &headers, &body).await }
    };
    Router::new().route(MCP_PATH, post(serve))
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

async fn serve<S: Stores>(
    state: &AppState<S>,
    api: Router,
    tools: Router,
    headers: &HeaderMap,
    body: &str,
) -> Response {
    if !origin_allowed(state, headers) {
        let why = "MCP is not served to other sites' pages";
        return Failure::new(ErrorCode::Forbidden, why).into_response();
    }
    let token = bearer(headers);
    let authenticated = match token {
        Some(token) => match by_token(state, token).await {
            Ok(_) => true,
            Err(refused) if refused.status() == StatusCode::UNAUTHORIZED => {
                return sign_in_first(state, headers, true);
            }
            Err(refused) => return refused,
        },
        None => false,
    };
    let version = headers.get(PROTOCOL_HEADER).map(|v| v.to_str().unwrap_or_default());
    if version.is_some_and(|v| !PROTOCOL_VERSIONS.contains(&v)) {
        let why = format!("this control plane speaks MCP {}", PROTOCOL_VERSIONS.join(", "));
        return Failure::new(ErrorCode::InvalidInput, why).into_response();
    }
    let surface = Surface::Http { authenticated };
    match mcp::step_on(body, surface) {
        Step::Answer(answer) => Json(answer).into_response(),
        Step::Notification => StatusCode::ACCEPTED.into_response(),
        Step::Call(call) => {
            let Some(token) = token else {
                return sign_in_first(state, headers, false);
            };
            let outcome = perform(api, token, call.op, &call.arguments).await;
            Json(call.finish(outcome)).into_response()
        }
        Step::Keyless(call) => {
            let outcome = perform_keyless(tools, call.tool, &call.arguments).await;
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

/// A keyless tool: POST its `/api/tools/*` path with MCP string arguments coerced to the API's JSON shapes.
async fn perform_keyless(
    tools: Router,
    tool: &KeylessTool,
    arguments: &Map<String, Value>,
) -> Result<Value, ApiError> {
    let body = keyless_body(tool, arguments);
    let unexpected = |why: String| ApiError::new(ErrorCode::Internal, why);
    let request = Request::builder()
        .method(HttpMethod::POST)
        .uri(tool.path)
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-weft-tool-source", MCP_KEYLESS_SOURCE)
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
    Err(serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| unexpected(format!("the control plane answered {status}"))))
}

/// MCP tools take strings (and boolean flags); the keyless HTTP APIs take numbers and JSON documents.
fn keyless_body(tool: &KeylessTool, arguments: &Map<String, Value>) -> Value {
    let mut body = Map::new();
    for input in tool.inputs {
        let Some(value) = arguments.get(input.name) else { continue };
        if input.flag {
            body.insert(input.name.to_owned(), value.clone());
            continue;
        }
        let Some(text) = value.as_str() else {
            body.insert(input.name.to_owned(), value.clone());
            continue;
        };
        if input.name == "vercel_json" {
            body.insert(
                input.name.to_owned(),
                serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned())),
            );
            continue;
        }
        if let Ok(n) = text.parse::<u64>() {
            body.insert(input.name.to_owned(), json!(n));
        } else if let Ok(n) = text.parse::<f64>() {
            body.insert(input.name.to_owned(), json!(n));
        } else {
            body.insert(input.name.to_owned(), Value::String(text.to_owned()));
        }
    }
    Value::Object(body)
}

#[cfg(test)]
#[path = "mcp_http_tests.rs"]
mod tests;
