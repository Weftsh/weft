//! `weft mcp`: every operation in the contract as an MCP tool, over stdin and stdout (JSON-RPC 2.0, one
//! message per line), for coding agents. Tools come from `weft_contracts::OPERATIONS` with no code per
//! operation: the method and path come from the contract, the inputs named in the path fill it, and the
//! rest form the JSON body. A flag (`dry_run`) is a boolean; every other input is text. A write's tool also
//! takes an `idempotency_key`, sent as the header. So the MCP surface cannot drift from the API.

use std::io::{BufRead, Write};

use serde_json::{Map, Value, json};
use weft_contracts::{ApiError, IDEMPOTENCY_KEY_ARGUMENT, Method, OPERATIONS, Operation};

pub(crate) const PROTOCOL_VERSION: &str = "2025-06-18";

/// Performs one operation against the API with the tool's arguments.
pub(crate) type Caller<'a> = dyn Fn(&Operation, &Map<String, Value>) -> Result<Value, ApiError> + 'a;

pub(crate) fn serve(
    input: &mut dyn BufRead,
    output: &mut dyn Write,
    call: &Caller<'_>,
) -> std::io::Result<()> {
    let mut line = String::new();
    while input.read_line(&mut line)? > 0 {
        if !line.trim().is_empty()
            && let Some(response) = handle(&line, call)
        {
            writeln!(output, "{response}")?;
            output.flush()?;
        }
        line.clear();
    }
    Ok(())
}

/// The answer to one message, or `None` for a notification (a message without an id).
pub(crate) fn handle(message: &str, call: &Caller<'_>) -> Option<Value> {
    let request: Value = match serde_json::from_str(message) {
        Ok(request) => request,
        Err(error) => return Some(failure(Value::Null, -32700, &format!("parse error: {error}"))),
    };
    let id = request.get("id").cloned()?;
    let method = request.get("method").and_then(Value::as_str).unwrap_or_default();
    Some(match method {
        "initialize" => answer(
            id,
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "weft", "version": env!("CARGO_PKG_VERSION") }
            }),
        ),
        "ping" => answer(id, json!({})),
        "tools/list" => answer(id, json!({ "tools": OPERATIONS.iter().map(tool).collect::<Vec<_>>() })),
        "tools/call" => answer(id, call_tool(request.get("params"), call)),
        _ => failure(id, -32601, &format!("method not found: {method}")),
    })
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
    json!({
        "name": op.mcp_tool,
        "description": op.summary,
        "inputSchema": { "type": "object", "properties": properties, "required": required, "additionalProperties": false }
    })
}

/// What a write's tool says of its idempotency key.
const KEY_SUMMARY: &str =
    "Send the same key when you retry this call: it then happens once, and the first answer comes back";

/// Whether `op` changes something, and so takes an idempotency key.
fn writes(op: &Operation) -> bool {
    op.method != Method::Get
}

fn call_tool(params: Option<&Value>, call: &Caller<'_>) -> Value {
    let name = params.and_then(|p| p.get("name")).and_then(Value::as_str).unwrap_or_default();
    let Some(op) = OPERATIONS.iter().find(|op| op.mcp_tool == name) else {
        return tool_error(&format!("there is no tool called `{name}`"));
    };
    let empty = Map::new();
    let arguments = params.and_then(|p| p.get("arguments")).and_then(Value::as_object).unwrap_or(&empty);
    if let Some(missing) =
        op.inputs.iter().find(|i| i.required && !arguments.get(i.name).is_some_and(Value::is_string))
    {
        return tool_error(&format!("`{}` is required: {}", missing.name, missing.summary));
    }
    let known =
        |k: &str| op.inputs.iter().any(|i| i.name == k) || (writes(op) && k == IDEMPOTENCY_KEY_ARGUMENT);
    if let Some(unknown) = arguments.keys().find(|k| !known(k)) {
        return tool_error(&format!("`{name}` takes no `{unknown}`"));
    }
    if let Some(flag) =
        op.inputs.iter().find(|i| i.flag && arguments.get(i.name).is_some_and(|v| !v.is_boolean()))
    {
        return tool_error(&format!("`{}` is true or false: {}", flag.name, flag.summary));
    }
    match call(op, arguments) {
        Ok(value) => json!({
            "content": [{ "type": "text", "text": serde_json::to_string_pretty(&value).unwrap_or_default() }],
            "isError": false
        }),
        Err(error) => tool_error(&format!(
            "{} ({})",
            error.message,
            serde_json::to_value(error.code).unwrap_or_default().as_str().unwrap_or("error")
        )),
    }
}

fn tool_error(message: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": message }], "isError": true })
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
