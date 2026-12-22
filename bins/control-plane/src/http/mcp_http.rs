//! MCP over Streamable HTTP: authenticated `/v1/mcp` (every contract operation; 401 on connect for OAuth 2.1
//! discovery) and unauthenticated `/v1/mcp/keyless` (stateless calculators). Dual-era: legacy `initialize`
//! clients keep working; modern clients use `server/discover` (`2026-07-28`) with elicitation, tasks, skills,
//! and `ui://` apps.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method as HttpMethod, Request, StatusCode, header};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::post;
use serde_json::{Map, Value, json};
use tower::ServiceExt;
use weft_contracts::keyless_mcp::KeylessTool;
use weft_contracts::mcp::{self, PROTOCOL_VERSIONS, Step, Surface, TaskMethod, ToolCall};
use weft_contracts::mcp_tasks;
use weft_contracts::{ApiError, ErrorCode, IDEMPOTENCY_KEY_HEADER, Method, Operation};
use weft_domain::{Caller, TeamId};

use super::Failure;
use super::auth::{bearer, by_token, from_here, unauthorized};
use super::mcp_http_elicit::{apply_elicited_fields, maybe_elicit};
use super::mcp_tasks_store::TaskOwner;
use super::oauth::{MCP_KEYLESS_PATH, MCP_PATH, resource_metadata_for};
use crate::state::{AppState, Stores};

const LARGEST_ANSWER: usize = 16 << 20;
const PROTOCOL_HEADER: &str = "mcp-protocol-version";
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
    let (team, caller) = match by_token(state, token).await {
        Ok(pair) => pair,
        Err(refused) => {
            return if refused.status() == StatusCode::UNAUTHORIZED {
                sign_in_first(state, headers, true)
            } else {
                refused
            };
        }
    };
    if let Err(response) = protocol_ok(headers) {
        return response;
    }
    let owner = task_owner(&team, &caller);
    match mcp::step_on(body, Surface::Http) {
        Step::Answer(answer) => Json(answer).into_response(),
        Step::Notification => StatusCode::ACCEPTED.into_response(),
        Step::Call(call) => Json(run_tool_call(state, api, token, owner, call).await).into_response(),
        Step::Task(task) => Json(run_task(state, &owner, task)).into_response(),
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
        Step::Call(_) | Step::Task(_) => sign_in_first(state, headers, false),
        Step::Keyless(call) => {
            let outcome = perform_keyless(tools, headers, call.tool, &call.arguments).await;
            Json(call.finish(outcome)).into_response()
        }
    }
}

fn task_owner(team: &TeamId, caller: &Caller) -> TaskOwner {
    TaskOwner { team: team.to_string(), caller: caller.identity() }
}

async fn run_tool_call<S: Stores>(
    state: &AppState<S>,
    api: Router,
    token: &str,
    owner: TaskOwner,
    mut call: ToolCall,
) -> Value {
    if let Some(elicited) = maybe_elicit(state, &owner, &call) {
        return call.reply(elicited);
    }
    if let Err(error) = apply_elicited_fields(&mut call) {
        return call.reply(error);
    }
    if mcp_tasks::is_long_running(call.op) && call.capabilities.tasks {
        return spawn_task(state, api, token, owner, call).await;
    }
    let outcome = perform(api, token, call.op, &call.arguments).await;
    call.finish(outcome)
}

async fn spawn_task<S: Stores>(
    state: &AppState<S>,
    api: Router,
    token: &str,
    owner: TaskOwner,
    call: ToolCall,
) -> Value {
    let store = state.mcp_tasks.clone();
    let created = match store.create(&owner, &format!("Running {}", call.op.mcp_tool), state.tokens.as_ref())
    {
        Ok(created) => created,
        Err(why) => return call.fail(-32029, &why),
    };
    let task_id = match created.get("taskId") {
        Some(Value::String(id)) => id.clone(),
        _ => return call.fail(-32603, "task store did not return a taskId"),
    };
    let op = call.op;
    let arguments = call.arguments.clone();
    let token = token.to_owned();
    let reply = call.reply(created);
    let handle = tokio::spawn({
        let store = store.clone();
        let task_id = task_id.clone();
        async move {
            let outcome = perform(api, &token, op, &arguments).await;
            match outcome {
                Ok(value) => {
                    let result = json!({
                        "content": [{ "type": "text", "text": serde_json::to_string_pretty(&value).unwrap_or_default() }],
                        "isError": false
                    });
                    store.complete(&task_id, result);
                }
                Err(error) => {
                    store.fail(&task_id, &error.message);
                }
            }
        }
    });
    store.track(&task_id, handle);
    reply
}

fn run_task<S: Stores>(state: &AppState<S>, owner: &TaskOwner, task: mcp::TaskCall) -> Value {
    let store = &state.mcp_tasks;
    let task_id = task.task_id.clone();
    match task.method {
        TaskMethod::Get => match store.get(owner, &task_id) {
            Some(result) => task.reply(result),
            None => task.fail(-32602, &format!("unknown task: {task_id}")),
        },
        TaskMethod::Result => match store.result_only(owner, &task_id) {
            Some(Ok(result)) => task.reply(result),
            Some(Err(error)) => json!({ "jsonrpc": "2.0", "id": task.id, "error": error }),
            None => task.fail(-32602, &format!("unknown task: {task_id}")),
        },
        TaskMethod::Cancel => match store.cancel(owner, &task_id) {
            Some(_) => task.reply(mcp_tasks::ack()),
            None => task.fail(-32602, &format!("unknown task: {task_id}")),
        },
        TaskMethod::Update => {
            if store.get(owner, &task_id).is_none() {
                return task.fail(-32602, &format!("unknown task: {task_id}"));
            }
            let _ = task.input_responses;
            task.reply(mcp_tasks::ack())
        }
    }
}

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
    if let Ok(error) = serde_json::from_slice::<ApiError>(&bytes) {
        return Err(error);
    }
    Err(tools_error(status, &bytes)
        .unwrap_or_else(|| unexpected(format!("the control plane answered {status}"))))
}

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
#[path = "mcp_http_wave2_tests.rs"]
mod wave2_tests;
