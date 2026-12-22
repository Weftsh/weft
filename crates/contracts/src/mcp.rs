//! Every operation in the contract as an MCP tool (JSON-RPC 2.0), with no code per operation: the method and
//! path come from the contract, the inputs named in the path fill it, and the rest form the JSON body (or the
//! query, for a read or a removal). A flag (`dry_run`) is a boolean; every other input is text. A write's tool
//! also takes an `idempotency_key`, sent as the header. So the MCP surface cannot drift from the API.
//!
//! Dual-era: legacy clients use `initialize` (2025-11-25 and earlier); modern clients use `server/discover`
//! and per-request `_meta` for `2026-07-28`. Both share this endpoint.
//!
//! Nothing here does I/O: `weft mcp` serves it over stdin and stdout, and the control plane at `/v1/mcp` over
//! HTTP, each performing a tool's call its own way.

use serde_json::{Map, Value, json};

use crate::idempotency::IDEMPOTENCY_KEY_ARGUMENT;
use crate::keyless_mcp::{self, KeylessTool};
use crate::mcp_annotations;
use crate::mcp_apps;
use crate::mcp_capabilities::{self, ClientCapabilities};
use crate::mcp_discover;
use crate::mcp_elicitation;
use crate::mcp_request::{check_inputs_allowing_deferred, check_keyless_inputs, tool_error, writes};
use crate::mcp_resources;
use crate::mcp_skills;
use crate::mcp_tasks;
use crate::{ApiError, OPERATIONS, Operation};

pub use crate::mcp_request::{OperationRequest, request_of, segment};

/// The version of MCP this server prefers for legacy `initialize` when the client asks for one it does not speak.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// Preferred modern protocol version for `server/discover` clients.
pub const MODERN_PROTOCOL_VERSION: &str = "2026-07-28";

/// The versions this server speaks: modern first, then legacy handshake versions.
pub const PROTOCOL_VERSIONS: [&str; 4] = ["2026-07-28", "2025-11-25", "2025-06-18", "2025-03-26"];

/// Which MCP surface is answering: stdio and authenticated HTTP list operations; keyless HTTP lists calculators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    /// `weft mcp` over stdin/stdout: every contract operation, after the person has signed in locally.
    Stdio,
    /// Authenticated `/v1/mcp`: every contract operation (OAuth 2.1 or bearer).
    Http,
    /// Unauthenticated `/v1/mcp/keyless`: the keyless tools in `keyless_mcp` only.
    Keyless,
}

/// What a message needs: an answer now, an operation or keyless tool performed first, a task method, or nothing.
#[derive(Debug)]
pub enum Step {
    Answer(Value),
    Call(ToolCall),
    Keyless(KeylessCall),
    /// `tasks/get`, `tasks/result`, `tasks/cancel`, or `tasks/update` — the transport holds the store.
    Task(TaskCall),
    Notification,
}

/// A task-extension method the control plane must service from its task store.
#[derive(Debug)]
pub struct TaskCall {
    pub id: Value,
    pub method: TaskMethod,
    pub task_id: String,
    pub input_responses: Option<Map<String, Value>>,
    pub capabilities: ClientCapabilities,
}

/// Which tasks.* method was called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskMethod {
    Get,
    /// Alias that returns the completed CallToolResult (or an error while still working).
    Result,
    Cancel,
    Update,
}

/// A tool's call, checked against its operation's inputs: what to perform, and how to answer once it is done.
#[derive(Debug)]
pub struct ToolCall {
    id: Value,
    pub op: &'static Operation,
    pub arguments: Map<String, Value>,
    pub capabilities: ClientCapabilities,
    pub input_responses: Option<Map<String, Value>>,
    pub request_state: Option<String>,
}

/// A keyless tool's call: the control plane POSTs to `/api/tools/*` with `source: mcp-keyless`.
#[derive(Debug)]
pub struct KeylessCall {
    id: Value,
    pub tool: &'static KeylessTool,
    pub arguments: Map<String, Value>,
}

impl ToolCall {
    /// The JSON-RPC id of this call.
    #[must_use]
    pub fn id(&self) -> &Value {
        &self.id
    }

    /// The answer to the call, from what the API said.
    #[must_use]
    pub fn finish(self, outcome: Result<Value, ApiError>) -> Value {
        finish_call(self.id, outcome)
    }

    /// Wrap an `input_required` or task result as a JSON-RPC answer for this call.
    #[must_use]
    pub fn reply(self, result: Value) -> Value {
        answer(self.id, result)
    }

    /// JSON-RPC error for this tool call (capacity, internal failure).
    #[must_use]
    pub fn fail(self, code: i64, text: &str) -> Value {
        failure(self.id, code, text)
    }
}

impl KeylessCall {
    /// The answer to the call, from what the keyless tool said.
    #[must_use]
    pub fn finish(self, outcome: Result<Value, ApiError>) -> Value {
        finish_call(self.id, outcome)
    }
}

impl TaskCall {
    /// JSON-RPC answer for this task method.
    #[must_use]
    pub fn reply(self, result: Value) -> Value {
        answer(self.id, result)
    }

    /// JSON-RPC error for this task method.
    #[must_use]
    pub fn fail(self, code: i64, text: &str) -> Value {
        failure(self.id, code, text)
    }
}

fn finish_call(id: Value, outcome: Result<Value, ApiError>) -> Value {
    let result = match outcome {
        Ok(value) => json!({
            "content": [{ "type": "text", "text": serde_json::to_string_pretty(&value).unwrap_or_default() }],
            "isError": false
        }),
        Err(error) => tool_error(&format!(
            "{} ({})",
            error.message,
            serde_json::to_value(error.code).unwrap_or_default().as_str().unwrap_or("error")
        )),
    };
    answer(id, result)
}

/// Capabilities advertised by `server/discover`.
#[must_use]
pub fn modern_capabilities() -> Value {
    json!({
        "tools": {},
        "resources": {},
        "extensions": {
            "io.modelcontextprotocol/tasks": {},
            "io.modelcontextprotocol/skills": { "directoryRead": false },
            "io.modelcontextprotocol/ui": {
                "mimeTypes": ["text/html;profile=mcp-app"]
            }
        }
    })
}

fn spoken(asked: Option<&str>) -> &'static str {
    PROTOCOL_VERSIONS.into_iter().find(|version| Some(*version) == asked).unwrap_or(PROTOCOL_VERSION)
}

/// Reads one message on the stdio surface (`weft mcp`).
#[must_use]
pub fn step(message: &str) -> Step {
    step_on(message, Surface::Stdio)
}

/// Reads one message for `surface` (stdio or HTTP, with or without a token).
#[must_use]
pub fn step_on(message: &str, surface: Surface) -> Step {
    let request: Value = match serde_json::from_str(message) {
        Ok(request) => request,
        Err(error) => return Step::Answer(failure(Value::Null, -32700, &format!("parse error: {error}"))),
    };
    let Some(id) = request.get("id").cloned() else {
        return Step::Notification;
    };
    // ast-grep-ignore: json-as-unwrap-or — MCP JSON-RPC may omit method; empty falls through to method-not-found
    let method = request.get("method").and_then(Value::as_str).unwrap_or_default();
    let params = request.get("params");
    Step::Answer(match method {
        "initialize" => answer(
            id,
            json!({
                "protocolVersion": spoken(params.and_then(|p| p.get("protocolVersion")).and_then(Value::as_str)),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "weft", "version": crate::VERSION }
            }),
        ),
        "server/discover" => answer(id, mcp_discover::result()),
        "ping" => answer(id, json!({})),
        "tools/list" => answer(id, json!({ "tools": listed(surface) })),
        "resources/list" => answer(id, mcp_resources::list_result()),
        "resources/read" => match params.and_then(|p| p.get("uri")).and_then(Value::as_str) {
            Some(uri) => match mcp_resources::read_result(uri) {
                Some(result) => answer(id, result),
                None => failure(id, -32602, &format!("unknown resource: {uri}")),
            },
            None => failure(id, -32602, "resources/read requires params.uri"),
        },
        "skills/list" => answer(id, mcp_skills::list_result()),
        "skills/get" => match params.and_then(|p| p.get("uri")).and_then(Value::as_str) {
            Some(uri) => match mcp_skills::get_result(uri) {
                Some(result) => answer(id, result),
                None => failure(id, -32602, &format!("unknown skill: {uri}")),
            },
            None => failure(id, -32602, "skills/get requires params.uri"),
        },
        "tools/call" => match checked_call(params, surface) {
            Ok(CallKind::Operation(op, arguments, caps, responses, state)) => {
                return Step::Call(ToolCall {
                    id,
                    op,
                    arguments,
                    capabilities: caps,
                    input_responses: responses,
                    request_state: state,
                });
            }
            Ok(CallKind::Keyless(tool, arguments)) => {
                return Step::Keyless(KeylessCall { id, tool, arguments });
            }
            Err(refused) => answer(id, refused),
        },
        "tasks/get" | "tasks/result" | "tasks/cancel" | "tasks/update" => {
            return task_step(id, method, params);
        }
        _ => failure(id, -32601, &format!("method not found: {method}")),
    })
}

fn task_step(id: Value, method: &str, params: Option<&Value>) -> Step {
    let Some(task_id) = mcp_tasks::task_id(params).map(str::to_owned) else {
        return Step::Answer(failure(id, -32602, &format!("{method} requires params.taskId")));
    };
    let method = match method {
        "tasks/get" => TaskMethod::Get,
        "tasks/result" => TaskMethod::Result,
        "tasks/cancel" => TaskMethod::Cancel,
        _ => TaskMethod::Update,
    };
    Step::Task(TaskCall {
        id,
        method,
        task_id,
        input_responses: mcp_tasks::update_responses(params).cloned(),
        capabilities: mcp_capabilities::from_params(params),
    })
}

fn listed(surface: Surface) -> Vec<Value> {
    match surface {
        Surface::Stdio | Surface::Http => OPERATIONS.iter().map(tool).collect(),
        Surface::Keyless => keyless_mcp::KEYLESS_TOOLS.iter().map(keyless_tool).collect(),
    }
}

fn keyless_tool(tool: &KeylessTool) -> Value {
    let mut entry = tool.as_mcp_tool();
    if let Some(uri) = mcp_apps::uri_for_keyless(tool.name)
        && let Some(obj) = entry.as_object_mut()
    {
        obj.insert("_meta".into(), mcp_apps::tool_ui_meta(uri));
    }
    entry
}

enum CallKind {
    Operation(
        &'static Operation,
        Map<String, Value>,
        ClientCapabilities,
        Option<Map<String, Value>>,
        Option<String>,
    ),
    Keyless(&'static KeylessTool, Map<String, Value>),
}

/// Performs one operation with a tool's arguments, as whoever serves the tools reaches the API.
pub type Perform<'a> = dyn Fn(&Operation, &Map<String, Value>) -> Result<Value, ApiError> + 'a;

/// The answer to one message, performing a tool's call with `call`; `None` for a notification.
/// Stdio only: keyless tools are not performed here. Task methods return JSON-RPC `-32601`
/// (async tasks need the HTTP MCP store).
pub fn handle(message: &str, call: &Perform<'_>) -> Option<Value> {
    match step(message) {
        Step::Answer(answer) => Some(answer),
        Step::Call(tool_call) => {
            let outcome = call(tool_call.op, &tool_call.arguments);
            Some(tool_call.finish(outcome))
        }
        Step::Task(task) => Some(task.fail(-32601, "async tasks are only available over HTTP MCP (/v1/mcp)")),
        Step::Keyless(_) | Step::Notification => None,
    }
}

fn tool(op: &Operation) -> Value {
    let properties: Map<String, Value> = op
        .inputs
        .iter()
        .map(|input| {
            let kind = if input.flag { "boolean" } else { "string" };
            (input.name.to_owned(), json!({ "type": kind, "description": input.summary }))
        })
        .chain(writes(op).then(|| {
            (IDEMPOTENCY_KEY_ARGUMENT.to_owned(), json!({ "type": "string", "description": KEY_SUMMARY }))
        }))
        .collect();
    let required: Vec<&str> = op.inputs.iter().filter(|i| i.required).map(|i| i.name).collect();
    let mut entry = json!({
        "name": op.mcp_tool,
        "description": op.summary,
        "inputSchema": { "type": "object", "properties": properties, "required": required, "additionalProperties": false },
        "annotations": mcp_annotations::for_operation(op).as_json()
    });
    if let Some(uri) = mcp_apps::uri_for_operation(op.id)
        && let Some(obj) = entry.as_object_mut()
    {
        obj.insert("_meta".into(), mcp_apps::tool_ui_meta(uri));
    }
    entry
}

const KEY_SUMMARY: &str =
    "Send the same key when you retry this call: it then happens once, and the first answer comes back";

fn checked_call(params: Option<&Value>, surface: Surface) -> Result<CallKind, Value> {
    // ast-grep-ignore: json-as-unwrap-or — tools/call without a name becomes "no tool called ``"
    let name = params.and_then(|p| p.get("name")).and_then(Value::as_str).unwrap_or_default();
    let arguments =
        params.and_then(|p| p.get("arguments")).and_then(Value::as_object).cloned().unwrap_or_default();
    let caps = mcp_capabilities::from_params(params);
    let responses = mcp_capabilities::input_responses(params).cloned();
    let state = mcp_capabilities::request_state(params).map(str::to_owned);
    if let Some(tool) = keyless_mcp::find(name) {
        return match surface {
            Surface::Stdio | Surface::Http => Err(tool_error(&format!("there is no tool called `{name}`"))),
            Surface::Keyless => {
                check_keyless_inputs(tool, &arguments)?;
                Ok(CallKind::Keyless(tool, arguments))
            }
        };
    }
    let Some(op) = OPERATIONS.iter().find(|op| op.mcp_tool == name) else {
        return Err(tool_error(&format!("there is no tool called `{name}`")));
    };
    if surface == Surface::Keyless {
        return Ok(CallKind::Operation(op, arguments, caps, responses, state));
    }
    // Stdio has no elicitation round-trip — never defer required inputs there.
    let deferred = if surface == Surface::Http { mcp_elicitation::deferred_required(op, &caps) } else { &[] };
    check_inputs_allowing_deferred(op.mcp_tool, op.inputs, writes(op), &arguments, deferred)?;
    Ok(CallKind::Operation(op, arguments, caps, responses, state))
}

fn answer(id: Value, result: Value) -> Value {
    message(id, "result", result)
}

fn failure(id: Value, code: i64, text: &str) -> Value {
    message(id, "error", json!({ "code": code, "message": text }))
}

fn message(id: Value, kind: &str, body: Value) -> Value {
    let mut message = Map::new();
    message.insert("jsonrpc".to_owned(), Value::from("2.0"));
    message.insert("id".to_owned(), id);
    message.insert(kind.to_owned(), body);
    Value::Object(message)
}

#[cfg(test)]
#[path = "mcp_tests.rs"]
mod tests;
