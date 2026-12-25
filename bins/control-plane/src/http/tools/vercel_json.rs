//! `POST /api/tools/vercel-json-check`: classify a vercel.json with Weft's real parser.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use tokio::task::JoinError;
use weft_adapter_config_vercel::{CompatibilityReport, analyze};
use weft_adapter_posthog::APP;
use weft_domain::Captured;

use super::{counted_in, json_response, source_label, tool_source};
use crate::errors::because;
use crate::state::{AppState, Stores};

pub(super) const LARGEST_BODY: usize = 65_536;

/// How long a file waits for its turn.
const LONGEST_WAIT: Duration = Duration::from_secs(5);

const USAGE_EVENT: &str = "weft_tool_vercel_json_check";
const UNSUPPORTED_EVENT: &str = "weft_tool_vercel_json_unsupported";

const SCHEMA_HINT: &str = r#"{
  "type": "object",
  "description": "Pass a vercel.json object as `vercel_json`, or the whole body as the vercel.json object. A raw JSON string in `vercel_json` is also accepted.",
  "properties": {
    "vercel_json": {
      "description": "A vercel.json object, or a JSON string of one",
      "oneOf": [{ "type": "object" }, { "type": "string" }]
    }
  }
}"#;

#[derive(Serialize)]
struct CheckAnswer<'a> {
    #[serde(flatten)]
    report: &'a CompatibilityReport,
    source: super::ToolSource,
}

pub(super) async fn check<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let parsed: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return json_response(
                StatusCode::BAD_REQUEST,
                json!({ "error": "Body must be valid JSON.", "schema": schema_value() }),
                &[],
            );
        }
    };

    let document = match unwrap_document(&parsed) {
        Ok(doc) => doc,
        Err(failure) => return json_response(StatusCode::BAD_REQUEST, failure, &[]),
    };

    let report = match report(&state.visitors.checks, document).await {
        Ok(Some(report)) => report,
        Ok(None) => {
            let busy = json!({ "error": "Too many files are being checked. Try again in a few seconds." });
            return json_response(StatusCode::SERVICE_UNAVAILABLE, busy, &[("retry-after", "5")]);
        }
        Err(error) => {
            let failed = json!({ "error": "The file could not be checked." });
            return because(&error, json_response(StatusCode::INTERNAL_SERVER_ERROR, failed, &[]));
        }
    };
    let source = tool_source(&headers);
    let user_agent = headers.get(axum::http::header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
    track(&state, &report, source, user_agent);

    json_response(StatusCode::OK, CheckAnswer { report: &report, source }, &[])
}

/// The report on `document`, made on a thread of its own and in its turn, or `None` when none came. A file's route
/// patterns take up to about a second to compile, and the threads that answer everyone else must not wait for them.
async fn report(checks: &Arc<Semaphore>, document: Value) -> Result<Option<CompatibilityReport>, JoinError> {
    let turn = tokio::time::timeout(LONGEST_WAIT, Arc::clone(checks).acquire_owned()).await;
    let Ok(Ok(turn)) = turn else { return Ok(None) };
    let made = tokio::task::spawn_blocking(move || {
        // Held until the work is done, also when whoever asked has gone.
        let _turn = turn;
        analyze(&document)
    });
    made.await.map(Some)
}

fn schema_value() -> Value {
    serde_json::from_str(SCHEMA_HINT).unwrap_or_else(|_| json!({}))
}

fn unwrap_document(body: &Value) -> Result<Value, Value> {
    let Some(object) = body.as_object() else {
        return Err(json!({
            "error": "Body must be a JSON object (a vercel.json, or `{ \"vercel_json\": … }`).",
            "schema": schema_value(),
        }));
    };
    if let Some(inner) = object.get("vercel_json") {
        return match inner {
            Value::String(text) => match serde_json::from_str::<Value>(text) {
                Ok(Value::Object(map)) => Ok(Value::Object(map)),
                Ok(_) => Err(json!({
                    "error": "`vercel_json` string must parse to a JSON object.",
                    "schema": schema_value(),
                    "fields": { "vercel_json": "must be a JSON object" },
                })),
                Err(_) => Err(json!({
                    "error": "`vercel_json` must be valid JSON when sent as a string.",
                    "schema": schema_value(),
                    "fields": { "vercel_json": "invalid JSON string" },
                })),
            },
            Value::Object(map) => Ok(Value::Object(map.clone())),
            _ => Err(json!({
                "error": "`vercel_json` must be a JSON object or a JSON string of one.",
                "schema": schema_value(),
                "fields": { "vercel_json": "must be an object or JSON string" },
            })),
        };
    }
    Ok(body.clone())
}

fn track<S: Stores>(
    state: &AppState<S>,
    report: &CompatibilityReport,
    source: super::ToolSource,
    user_agent: &str,
) {
    let Some(analytics) = counted_in(state, source) else { return };
    let source_label = source_label(source);
    let ua = user_agent.chars().take(512).collect::<String>();
    let now = state.clock.now();
    let usage = Captured {
        event: USAGE_EVENT.to_owned(),
        distinct_id: format!("tool:{source_label}"),
        properties: BTreeMap::from([
            ("product".to_owned(), APP.to_owned()),
            ("source".to_owned(), source_label.to_owned()),
            ("user_agent".to_owned(), ua.clone()),
            ("grade".to_owned(), format!("{:?}", report.grade)),
            ("supported_count".to_owned(), report.counts.supported.to_string()),
            ("mapped_count".to_owned(), report.counts.mapped.to_string()),
            ("warning_count".to_owned(), report.counts.warnings.to_string()),
            ("unsupported_count".to_owned(), report.counts.unsupported.to_string()),
            ("has_fatal".to_owned(), report.fatal.is_some().to_string()),
        ]),
        numbers: BTreeMap::new(),
        at: now,
    };
    let mut events = vec![usage];
    let mut paths: Vec<String> = report.unsupported.iter().map(|n| n.path.clone()).collect();
    if let Some(fatal) = &report.fatal {
        paths.push(fatal.path.clone());
    }
    let paths = anonymize_paths(paths);
    if !paths.is_empty() {
        events.push(Captured {
            event: UNSUPPORTED_EVENT.to_owned(),
            distinct_id: format!("tool:{source_label}"),
            properties: BTreeMap::from([
                ("product".to_owned(), APP.to_owned()),
                ("source".to_owned(), source_label.to_owned()),
                ("user_agent".to_owned(), ua),
                ("unsupported_paths".to_owned(), serde_json::to_string(&paths).unwrap_or_default()),
            ]),
            numbers: BTreeMap::new(),
            at: now,
        });
    }
    crate::loops::aside(async move {
        if let Err(error) = analytics.capture_boxed(events).await {
            tracing::warn!(event = USAGE_EVENT, %error, "the use of a tool was not counted");
        }
    });
}

fn anonymize_paths(paths: Vec<String>) -> Vec<String> {
    paths
        .into_iter()
        .filter(|path| {
            !path.is_empty()
                && path.len() <= 256
                && !path.chars().any(|c| matches!(c, '\n' | '\r' | '\t'))
                && !path.contains('=')
                && !path.contains("://")
                && !path.contains('@')
        })
        .collect()
}
