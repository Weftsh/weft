//! MCP over Streamable HTTP (decisions 0161 and 0213): authenticated `/v1/mcp` (every contract operation;
//! 401 on connect for OAuth 2.1 discovery) and unauthenticated `/v1/mcp/keyless` (stateless calculators).
//! Authenticated calls go through this control plane's API in process; keyless calls POST to `/api/tools/*`
//! with PostHog `source: mcp-keyless`, saying whose request it is, decided here once, for the tools' rate. A client of
//! MCP's newest revision may be asked first, or given a task, in `mcp_calls` (decision 0238).

use std::collections::BTreeMap;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::{DefaultBodyLimit, FromRequest, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method as HttpMethod, StatusCode, header};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::post;
use serde::Deserialize;
use serde_json::{Map, Value};
use tower::ServiceExt;
use weft_contracts::keyless_mcp::KeylessTool;
use weft_contracts::mcp::{self, Headers, PROTOCOL_VERSIONS, Step, Surface};
use weft_contracts::{ApiError, ErrorCode, IDEMPOTENCY_KEY_HEADER, Method, Operation};
use weft_domain::Caller;

use super::Failure;
use super::auth::{bearer, by_token, from_here, unauthorized};
use super::mcp_calls;
use super::mcp_signed::Asker;
use super::oauth::{MCP_KEYLESS_PATH, MCP_PATH, resource_metadata_for};
use super::tools::{LARGEST_BODY, largest_body};
use crate::state::{AppState, Stores};
use crate::visitors::Visitor;

/// The largest answer of the API a tool call reads: a project's whole log page is the longest.
const LARGEST_ANSWER: usize = 16 << 20;
/// The largest answer of a keyless tool a call passes on: many times any tool's own. An answer is read, written out again
/// and escaped into the call's, so a larger one costs several times its size, for anyone who asks.
const LARGEST_KEYLESS_ANSWER: usize = 1 << 20;
/// The header a client names the MCP version it speaks in, after `initialize`.
const PROTOCOL_HEADER: &str = "mcp-protocol-version";
/// How keyless tools tag PostHog and the JSON body (`X-Weft-Tool-Source`).
const MCP_KEYLESS_SOURCE: &str = "mcp-keyless";

/// The largest message a signed-in client sends: a call with the longest variable or job payload there is (64 KB), six
/// bytes to a character as JSON writes it at its longest.
const LARGEST_MESSAGE: usize = 512 * 1024;
/// The largest keyless message: the largest body a keyless tool takes, and the call around it. Anyone may send one, and
/// reading it as JSON takes up to three hundred times its size in memory.
const LARGEST_KEYLESS_MESSAGE: usize = LARGEST_BODY + 16 * 1024;
/// How many keyless messages a visitor sends a minute, whatever they say: twice what its tools together answer it.
const KEYLESS_A_MINUTE: u32 = 300;

/// `/v1/mcp` (auth) and `/v1/mcp/keyless` (no token): authenticated calls go to `api`, keyless to `tools`.
pub(super) fn routes<S: Stores>(api: Router, tools: Router) -> Router<AppState<S>> {
    let auth = move |State(state): State<AppState<S>>, request: Request| {
        let api = api.clone();
        async move { serve_auth(&state, api, request).await }
    };
    let keyless = move |State(state): State<AppState<S>>, request: Request| {
        let tools = tools.clone();
        async move { serve_keyless(&state, tools, request).await }
    };
    Router::new()
        .route(MCP_PATH, post(auth).layer(DefaultBodyLimit::max(LARGEST_MESSAGE)))
        .route(MCP_KEYLESS_PATH, post(keyless).layer(DefaultBodyLimit::max(LARGEST_KEYLESS_MESSAGE)))
}

/// The message a request carries, read only once its sender is known, or counted, and only up to its route's limit.
async fn message_of(request: Request) -> Result<String, Response> {
    String::from_request(request, &()).await.map_err(IntoResponse::into_response)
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

/// 429 for an address that has sent more keyless messages than it may, whatever they say, with how long to wait.
fn too_many(wait: u64) -> Response {
    let why = format!(
        "too many requests from this address: MCP without signing in takes {KEYLESS_A_MINUTE} a minute, try again in {}",
        seconds(wait)
    );
    let mut response = Failure::new(ErrorCode::RateLimited, why).into_response();
    response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from(wait));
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

/// What a message's headers say of it, as MCP's newest revision has them say it. One that is not text says something no
/// body does.
fn said_in(headers: &HeaderMap) -> Headers<'_> {
    let said = |name: &str| headers.get(name).map(|value| value.to_str().unwrap_or_default());
    Headers { version: said(PROTOCOL_HEADER), method: said("mcp-method"), name: said("mcp-name") }
}

/// 400 for a version this control plane does not speak, in the words a client of before the newest is answered.
fn unspoken() -> Response {
    let why = format!("this control plane speaks MCP {}", PROTOCOL_VERSIONS.join(", "));
    Failure::new(ErrorCode::InvalidInput, why).into_response()
}

/// Reads a message for `surface`, or refuses it before there is anything to do for it.
async fn read<S: Stores>(state: &AppState<S>, surface: Surface, request: Request) -> Result<Step, Response> {
    let headers = &request.headers().clone();
    let said = said_in(headers);
    let body = match message_of(request).await {
        Ok(body) => body,
        Err(_) if said.name_no_version_served() => return Err(unspoken()),
        Err(refused) => return Err(refused),
    };
    let dashboard = state.dashboard.is_some().then_some(state.public_url.as_str());
    match mcp::step_over_http(&body, surface, &said, dashboard) {
        Step::Answer(answer) => Err(Json(answer).into_response()),
        Step::Refused(refused) => {
            let status = StatusCode::from_u16(refused.status).unwrap_or(StatusCode::BAD_REQUEST);
            Err((status, Json(refused.answer)).into_response())
        }
        Step::UnknownVersion => Err(unspoken()),
        Step::Notification => Err(StatusCode::ACCEPTED.into_response()),
        asked => Ok(asked),
    }
}

async fn serve_auth<S: Stores>(state: &AppState<S>, api: Router, request: Request) -> Response {
    let headers = &request.headers().clone();
    if !origin_allowed(state, headers) {
        return Failure::new(ErrorCode::Forbidden, "MCP is not served to other sites' pages").into_response();
    }
    let Some(token) = bearer(headers) else {
        return sign_in_first(state, headers, false);
    };
    let holder = match by_token(state, token).await {
        Ok(holder) => holder,
        Err(refused) if refused.status() == StatusCode::UNAUTHORIZED => {
            return sign_in_first(state, headers, true);
        }
        Err(refused) => return refused,
    };
    let asker = Asker { team: &holder.team, caller: &holder.caller, token };
    let surface = match holder.caller {
        Caller::Reader { .. } => Surface::Reader,
        _ => Surface::Http,
    };
    match read(state, surface, request).await {
        Ok(Step::Call(call)) => Json(mcp_calls::answer(state, api, &asker, call).await).into_response(),
        Ok(Step::Task(task)) => Json(mcp_calls::task(state, api, &asker, task).await).into_response(),
        Ok(_) => {
            Failure::new(ErrorCode::InvalidInput, "keyless tools are at /v1/mcp/keyless").into_response()
        }
        Err(answered) => answered,
    }
}

async fn serve_keyless<S: Stores>(state: &AppState<S>, tools: Router, request: Request) -> Response {
    let headers = &request.headers().clone();
    if !origin_allowed(state, headers) {
        return Failure::new(ErrorCode::Forbidden, "MCP is not served to other sites' pages").into_response();
    }
    let visitor = Visitor(state.visitors.address(request.extensions(), headers));
    if let Err(wait) = state.visitors.take(MCP_KEYLESS_PATH, visitor, KEYLESS_A_MINUTE, state.clock.now()) {
        return if said_in(headers).name_no_version_served() { unspoken() } else { too_many(wait) };
    }
    match read(state, Surface::Keyless, request).await {
        Ok(Step::Keyless(call)) => {
            let outcome = perform_keyless(tools, visitor, headers, call.tool, &call.arguments).await;
            Json(call.finish(outcome)).into_response()
        }
        Ok(_) => sign_in_first(state, headers, false),
        Err(answered) => answered,
    }
}

/// `op` with `arguments`, asked of the API in process with the caller's token, as the CLI asks it over HTTP.
pub(super) async fn perform(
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

/// A keyless tool: POST its `/api/tools/*` path for `visitor`, whom its rate counts, with their User-Agent.
async fn perform_keyless(
    tools: Router,
    visitor: Visitor,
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
        .header("x-weft-tool-source", MCP_KEYLESS_SOURCE)
        .extension(visitor);
    if let Some(value) = headers.get(header::USER_AGENT) {
        request = request.header(header::USER_AGENT, value);
    }
    let request = request
        .body(Body::from(body.to_string()))
        .map_err(|error| unexpected(format!("the keyless call could not be made: {error}")))?;
    let Ok(response) = tools.oneshot(request).await;
    read_tool_answer(tool, response).await
}

/// How a keyless tool says no, to the site's pages as well as here: why, and what is wrong with each input.
#[derive(Deserialize)]
struct ToolRefused {
    error: String,
    #[serde(default)]
    fields: BTreeMap<String, String>,
}

/// What a keyless tool answered, its refusal said as the API says one: an agent reads only the words and the code, never
/// the status or `Retry-After`.
async fn read_tool_answer(tool: &KeylessTool, response: Response) -> Result<Value, ApiError> {
    let refused = |code: ErrorCode, why: String| Err(ApiError::new(code, why));
    let (status, name) = (response.status(), tool.name);
    let wait = response.headers().get(header::RETRY_AFTER).and_then(|v| v.to_str().ok()?.parse().ok());
    let Ok(bytes) = to_bytes(response.into_body(), LARGEST_KEYLESS_ANSWER).await else {
        let why = format!("`{name}` has more to say of this than one call answers: send it less at once");
        return refused(ErrorCode::InvalidInput, why);
    };
    if status.is_success() {
        return serde_json::from_slice(&bytes).or_else(|error| {
            refused(ErrorCode::Internal, format!("`{name}`'s answer is not JSON: {error}"))
        });
    }
    if status == StatusCode::TOO_MANY_REQUESTS {
        let wait = seconds(wait.unwrap_or(1));
        return refused(ErrorCode::RateLimited, format!("`{name}` is called too often: try again in {wait}"));
    }
    if status == StatusCode::PAYLOAD_TOO_LARGE {
        let most = largest_body(tool.path) / 1024;
        return refused(ErrorCode::InvalidInput, format!("`{name}` takes {most} KB at most: send it less"));
    }
    let code = if status.is_client_error() { ErrorCode::InvalidInput } else { ErrorCode::Internal };
    match serde_json::from_slice::<ToolRefused>(&bytes) {
        Ok(said) => {
            let fields =
                said.fields.iter().map(|(input, why)| format!(" `{input}` {why}.")).collect::<String>();
            refused(code, format!("{}{fields}", said.error))
        }
        Err(_) => refused(code, format!("`{name}` answered {status}")),
    }
}

/// How long to wait, in words.
fn seconds(wait: u64) -> String {
    if wait == 1 { "1 second".to_owned() } else { format!("{wait} seconds") }
}

pub(super) async fn read_api_answer(response: Response) -> Result<Value, ApiError> {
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

#[cfg(test)]
#[path = "mcp_newest_http_tests.rs"]
pub(in crate::http) mod newest_tests;

#[cfg(test)]
#[path = "mcp_rate_tests.rs"]
mod rate_tests;
