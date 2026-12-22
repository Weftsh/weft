//! Build an HTTP request from an MCP tool's arguments, and validate tool inputs.

use serde_json::{Map, Value, json};

use crate::idempotency::IDEMPOTENCY_KEY_ARGUMENT;
use crate::keyless_mcp;
use crate::{Method, Operation};

/// One operation as an HTTP request: its method, its path with the query, its body, and its idempotency key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationRequest {
    pub method: Method,
    pub path: String,
    /// The JSON body, for every method but `GET` and `DELETE`, which put their inputs in the query.
    pub body: Option<Value>,
    pub idempotency_key: Option<String>,
}

/// How the API is asked for `op` with `inputs`: each input named in the path fills it, the rest go in the query
/// (`GET`, `DELETE`) or the body, and an idempotency key goes in its header, never in the path or the body.
#[must_use]
pub fn request_of(op: &Operation, inputs: &Map<String, Value>) -> OperationRequest {
    let mut path = op.path.to_owned();
    let mut body = Map::new();
    let mut query = Vec::new();
    let idempotency_key = inputs.get(IDEMPOTENCY_KEY_ARGUMENT).and_then(Value::as_str).map(str::to_owned);
    for (name, value) in inputs.iter().filter(|(name, _)| *name != IDEMPOTENCY_KEY_ARGUMENT) {
        let text = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
        if op.in_path(name) {
            path = path.replace(&format!("{{{name}}}"), &segment(&text));
        } else if op.uses_query() {
            query.push(format!("{}={}", segment(name), segment(&text)));
        } else {
            body.insert(name.clone(), value.clone());
        }
    }
    if !query.is_empty() {
        path = format!("{path}?{}", query.join("&"));
    }
    let body = (!op.uses_query()).then_some(Value::Object(body));
    OperationRequest { method: op.method, path, body, idempotency_key }
}

/// `value` as one path segment or query value: letters, digits, `-` and `_` as they are, every other byte
/// percent-encoded, so no input can add a segment, a query parameter or a fragment.
#[must_use]
pub fn segment(value: &str) -> String {
    value
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// Whether `op` changes something, and so takes an idempotency key.
#[must_use]
pub fn writes(op: &Operation) -> bool {
    op.method != Method::Get
}

/// Validate operation tool arguments; `Err` is a CallToolResult with `isError: true`.
pub fn check_inputs(
    name: &str,
    inputs: &[crate::Input],
    takes_key: bool,
    arguments: &Map<String, Value>,
) -> Result<(), Value> {
    check_inputs_allowing_deferred(name, inputs, takes_key, arguments, &[])
}

/// Like `check_inputs`, but required names in `deferred` may be absent (filled later by elicitation).
pub fn check_inputs_allowing_deferred(
    name: &str,
    inputs: &[crate::Input],
    takes_key: bool,
    arguments: &Map<String, Value>,
    deferred: &[&str],
) -> Result<(), Value> {
    if let Some(missing) = inputs.iter().find(|i| {
        i.required && !deferred.contains(&i.name) && !arguments.get(i.name).is_some_and(Value::is_string)
    }) {
        return Err(tool_error(&format!("`{}` is required: {}", missing.name, missing.summary)));
    }
    let known = |k: &str| inputs.iter().any(|i| i.name == k) || (takes_key && k == IDEMPOTENCY_KEY_ARGUMENT);
    if let Some(unknown) = arguments.keys().find(|k| !known(k)) {
        return Err(tool_error(&format!("`{name}` takes no `{unknown}`")));
    }
    if let Some(flag) =
        inputs.iter().find(|i| i.flag && arguments.get(i.name).is_some_and(|v| !v.is_boolean()))
    {
        return Err(tool_error(&format!("`{}` is true or false: {}", flag.name, flag.summary)));
    }
    Ok(())
}

/// Validate keyless tool arguments.
pub fn check_keyless_inputs(
    tool: &keyless_mcp::KeylessTool,
    arguments: &Map<String, Value>,
) -> Result<(), Value> {
    if let Some(missing) = tool.inputs.iter().find(|i| i.required && !arguments.contains_key(i.name)) {
        return Err(tool_error(&format!("`{}` is required: {}", missing.name, missing.summary)));
    }
    if let Some(unknown) = arguments.keys().find(|k| !tool.inputs.iter().any(|i| i.name == *k)) {
        return Err(tool_error(&format!("`{}` takes no `{unknown}`", tool.name)));
    }
    keyless_mcp::body_from_arguments(tool, arguments).map_err(|why| tool_error(&why))?;
    Ok(())
}

/// CallToolResult error envelope.
#[must_use]
pub fn tool_error(message: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": message }], "isError": true })
}
