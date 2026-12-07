//! The API as an OpenAPI 3.1 document (decision 0110), made from the one contract: every operation in `OPERATIONS`
//! with its path, method, inputs, summary and what a token needs, and what it answers (`answers::ANSWERS`), each
//! answer's schema derived from the contract's own types. `docs/openapi.json` is this document, held to it by a test
//! (`WEFT_WRITE=1 cargo nextest run -p weft-contracts openapi` rewrites it), and the control plane serves it at
//! `/v1/openapi.json`.

use serde_json::{Map, Value, json};

use crate::answers::{Schemas, answer, keep};
use crate::idempotency::IDEMPOTENCY_KEY_HEADER;
use crate::operations::{Input, Method, Operation};
use crate::{ApiError, OPERATIONS};

/// Where the control plane serves the document, to anyone: it says nothing the repository does not.
pub const OPENAPI_ROUTE: &str = "/v1/openapi.json";

/// The document.
pub fn document() -> Value {
    let mut schemas = Schemas::new();
    keep::<ApiError>(&mut schemas);
    let mut paths = Map::new();
    for op in OPERATIONS {
        let item = paths.entry(op.path).or_insert_with(|| json!({}));
        if let Some(item) = item.as_object_mut() {
            item.insert(op.method.as_str().to_lowercase(), operation(op, &mut schemas));
        }
    }
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Weft Deploy",
            "version": crate::version::VERSION,
            "description": "The control plane's API: every operation the dashboard, the `weft` CLI and its MCP \
                server use, made from the one contract they are all checked against. Send a token as \
                `Authorization: Bearer <token>`. A write may carry an `Idempotency-Key`: the same key on a retry \
                gets the first answer back, and the write happens once.",
            "license": { "name": "FSL-1.1-ALv2", "identifier": "FSL-1.1-ALv2" },
        },
        "paths": paths,
        "components": {
            "schemas": schemas,
            "securitySchemes": { "token": { "type": "http", "scheme": "bearer" } },
        },
        "security": [{ "token": [] }],
    })
}

/// The document as it is kept, pretty and ending in a newline.
pub fn written() -> String {
    let mut text = serde_json::to_string_pretty(&document()).unwrap_or_default();
    text.push('\n');
    text
}

fn operation(op: &Operation, schemas: &mut Schemas) -> Value {
    let mut parameters: Vec<Value> = op
        .inputs
        .iter()
        .filter(|input| op.in_path(input.name) || op.uses_query())
        .map(|input| parameter(op, input))
        .collect();
    if op.method != Method::Get {
        parameters.push(json!({
            "name": IDEMPOTENCY_KEY_HEADER,
            "in": "header",
            "required": false,
            "description": "The same key on a retry gets the first answer back, and the write happens once",
            "schema": { "type": "string" },
        }));
    }
    let mut out = json!({
        "operationId": op.id,
        "summary": op.summary,
        "tags": [op.id.split('.').next().unwrap_or(op.id)],
        "parameters": parameters,
        "responses": responses(op, schemas),
        "x-weft-cli": format!("weft {}", op.cli.join(" ")),
        "x-weft-mcp-tool": op.mcp_tool,
        "x-weft-token": op.guard.needs(),
    });
    if let (Some(body), Some(out)) = (request_body(op), out.as_object_mut()) {
        out.insert("requestBody".into(), body);
    }
    out
}

fn parameter(op: &Operation, input: &Input) -> Value {
    let in_path = op.in_path(input.name);
    json!({
        "name": input.name,
        "in": if in_path { "path" } else { "query" },
        "required": in_path || input.required,
        "description": input.summary,
        "schema": value_schema(input),
    })
}

/// The JSON body of a `POST` or `PUT`: every input its path does not hold.
fn request_body(op: &Operation) -> Option<Value> {
    if op.uses_query() {
        return None;
    }
    let fields: Vec<&Input> = op.inputs.iter().filter(|input| !op.in_path(input.name)).collect();
    if fields.is_empty() {
        return None;
    }
    let properties: Map<String, Value> = fields
        .iter()
        .map(|input| {
            let mut schema = value_schema(input);
            if let Some(schema) = schema.as_object_mut() {
                schema.insert("description".into(), input.summary.into());
            }
            (input.name.to_string(), schema)
        })
        .collect();
    let required: Vec<&str> = fields.iter().filter(|input| input.required).map(|input| input.name).collect();
    Some(json!({
        "required": !required.is_empty(),
        "content": { "application/json": { "schema": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        } } },
    }))
}

/// A value is text; a flag is on or off.
fn value_schema(input: &Input) -> Value {
    if input.flag { json!({ "type": "boolean" }) } else { json!({ "type": "string" }) }
}

fn responses(op: &Operation, schemas: &mut Schemas) -> Value {
    let mut out = Map::new();
    if let Some(answer) = answer(op.id) {
        let body = answer.body.schema(schemas);
        for (i, status) in answer.statuses.iter().enumerate() {
            let said = if i == 0 { "Done" } else { "Already so: nothing changed" };
            out.insert(status.to_string(), content(said, &body));
        }
        if let Some(dry_run) = answer.dry_run {
            out.insert(
                "200".into(),
                content("A dry run: what it would do, and nothing done", &dry_run.schema(schemas)),
            );
        }
    }
    let error = json!({ "$ref": "#/components/schemas/ApiError" });
    out.insert(
        "default".into(),
        content("Refused or failed: its code, which says the HTTP status, and why in words", &error),
    );
    Value::Object(out)
}

fn content(description: &str, schema: &Value) -> Value {
    json!({ "description": description, "content": { "application/json": { "schema": schema } } })
}

/// Whether `body`, which a request to the operation `id` answered with `status`, is what `document` says it answers:
/// its schema for that status, or the error's for any other. Unknown fields are refused, so the document names every
/// one the API sends.
pub fn answer_fits(document: &Value, id: &str, status: u16, body: &Value) -> Result<(), String> {
    let op = OPERATIONS.iter().find(|op| op.id == id).ok_or_else(|| format!("no operation `{id}`"))?;
    let method = op.method.as_str().to_lowercase();
    let responses = document
        .get("paths")
        .and_then(|paths| paths.get(op.path))
        .and_then(|item| item.get(&method))
        .and_then(|operation| operation.get("responses"))
        .ok_or_else(|| format!("the document does not list `{id}`"))?;
    let response = match responses.get(status.to_string()) {
        Some(response) => response,
        None if (200..300).contains(&status) => {
            return Err(format!("`{id}` answered {status}, which the document does not say it answers"));
        }
        None => responses.get("default").ok_or_else(|| format!("`{id}` says nothing of a refusal"))?,
    };
    let schema = response
        .get("content")
        .and_then(|content| content.get("application/json"))
        .and_then(|json| json.get("schema"))
        .ok_or_else(|| format!("`{id}` answers {status} with no JSON schema"))?;
    crate::conform::fits(document, schema, body)
}

#[cfg(test)]
#[path = "openapi_tests.rs"]
mod tests;
