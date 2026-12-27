//! `POST /api/tools/nextjs-dockerfile`: emit a Next.js standalone Dockerfile for Weft.

use std::collections::BTreeMap;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::Serialize;
use serde_json::{Value, json};
use weft_adapter_posthog::APP;
use weft_domain::{Captured, Outside, Property};

use super::dockerfile_gen::{NormalizedInput, PackageManager, generate};
use super::{counted_in, json_response, source_label, tool_source};
use crate::state::{AppState, Stores};

pub(super) const LARGEST_BODY: usize = 4_096;

const EVENT: &str = "weft_tool_nextjs_dockerfile";

const SCHEMA_HINT: &str = r#"{
  "type": "object",
  "properties": {
    "package_manager": { "enum": ["npm", "pnpm", "yarn"], "default": "npm" },
    "node_major": { "enum": [20, 22], "default": 22 },
    "output": { "enum": ["standalone"], "default": "standalone" }
  }
}"#;

#[derive(Serialize)]
struct Answer {
    dockerfile: String,
    next_config_snippet: String,
    notes: Vec<&'static str>,
    source: super::ToolSource,
}

pub(super) async fn generate_handler<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let parsed: Value = if body.is_empty() {
        json!({})
    } else {
        match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(_) => {
                return json_response(
                    StatusCode::BAD_REQUEST,
                    json!({ "error": "Body must be valid JSON.", "schema": schema_value() }),
                    &[],
                );
            }
        }
    };

    let input = match validate(&parsed) {
        Ok(input) => input,
        Err(failure) => return json_response(StatusCode::BAD_REQUEST, failure, &[]),
    };

    let result = generate(input);
    let source = tool_source(&headers);
    let user_agent = headers.get(axum::http::header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
    track(&state, &input, source, user_agent);

    json_response(
        StatusCode::OK,
        Answer {
            dockerfile: result.dockerfile,
            next_config_snippet: result.next_config_snippet,
            notes: result.notes,
            source,
        },
        &[],
    )
}

fn schema_value() -> Value {
    serde_json::from_str(SCHEMA_HINT).unwrap_or_else(|_| json!({}))
}

fn validate(body: &Value) -> Result<NormalizedInput, Value> {
    let Some(object) = body.as_object() else {
        return Err(json!({
            "error": "Body must be a JSON object.",
            "schema": schema_value(),
        }));
    };
    let mut fields = serde_json::Map::new();
    let package_manager = match object.get("package_manager") {
        None => PackageManager::Npm,
        Some(Value::String(s)) => match s.as_str() {
            "npm" => PackageManager::Npm,
            "pnpm" => PackageManager::Pnpm,
            "yarn" => PackageManager::Yarn,
            _ => {
                fields.insert("package_manager".into(), json!("must be npm, pnpm, or yarn"));
                PackageManager::Npm
            }
        },
        _ => {
            fields.insert("package_manager".into(), json!("must be npm, pnpm, or yarn"));
            PackageManager::Npm
        }
    };
    let node_major = match object.get("node_major") {
        None => Some(22),
        Some(Value::Number(n)) => n.as_u64().and_then(|n| match n {
            20 | 22 => Some(n as u32),
            _ => None,
        }),
        _ => None,
    };
    if object.get("node_major").is_some() && node_major.is_none() {
        fields.insert("node_major".into(), json!("must be 20 or 22"));
    }
    if let Some(output) = object.get("output")
        && output.as_str() != Some("standalone")
    {
        fields.insert("output".into(), json!("must be standalone"));
    }
    if !fields.is_empty() {
        return Err(json!({
            "error": "Invalid Next.js Dockerfile input.",
            "fields": fields,
            "schema": schema_value(),
        }));
    }
    Ok(NormalizedInput { package_manager, node_major: node_major.unwrap_or(22) })
}

fn track<S: Stores>(
    state: &AppState<S>,
    input: &NormalizedInput,
    source: super::ToolSource,
    user_agent: &str,
) {
    let Some(analytics) = counted_in(state, source) else { return };
    let source_label = source_label(source);
    let agent = Property::outside(Outside::UserAgent, user_agent.chars().take(512).collect::<String>());
    let pm = match input.package_manager {
        PackageManager::Npm => "npm",
        PackageManager::Pnpm => "pnpm",
        PackageManager::Yarn => "yarn",
    };
    let event = Captured {
        event: EVENT.to_owned(),
        distinct_id: format!("tool:{source_label}"),
        properties: BTreeMap::from([
            ("product".to_owned(), APP.into()),
            ("source".to_owned(), source_label.into()),
            ("user_agent".to_owned(), agent),
            ("package_manager".to_owned(), pm.into()),
            ("node_major".to_owned(), input.node_major.into()),
        ]),
        numbers: BTreeMap::new(),
        at: state.clock.now(),
    };
    crate::loops::aside(async move {
        if let Err(error) = analytics.capture_boxed(vec![event]).await {
            tracing::warn!(event = EVENT, %error, "the use of a tool was not counted");
        }
    });
}
