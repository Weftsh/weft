//! `POST /api/tools/vercel-json-check`: classify a vercel.json with Weft's real parser.

use std::collections::BTreeMap;
use std::sync::LazyLock;
use std::time::Instant;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::Serialize;
use serde_json::{Value, json};
use weft_adapter_config_vercel::{CompatibilityReport, analyze};
use weft_adapter_posthog::APP;
use weft_domain::Captured;

use super::rate_limit::IpRateLimiter;
use super::{client_ip, json_response, tool_source};
use crate::state::{AppState, Stores};

pub(super) const LARGEST_BODY: usize = 65_536;

static LIMITER: LazyLock<IpRateLimiter> = LazyLock::new(IpRateLimiter::new);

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
    let limited = LIMITER.take(&client_ip(&headers), Instant::now());
    if !limited.allowed {
        return json_response(
            StatusCode::TOO_MANY_REQUESTS,
            json!({
                "error": "Too many requests. Retry after the Retry-After seconds.",
                "code": "rate_limited"
            }),
            &[
                ("retry-after", &limited.retry_after_seconds.to_string()),
                ("x-ratelimit-limit", &limited.limit.to_string()),
                ("x-ratelimit-remaining", "0"),
            ],
        );
    }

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

    let report = analyze(&document);
    let source = tool_source(&headers);
    let user_agent = headers.get(axum::http::header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
    track(&state, &report, source, user_agent);

    json_response(
        StatusCode::OK,
        CheckAnswer { report: &report, source },
        &[
            ("x-ratelimit-limit", &limited.limit.to_string()),
            ("x-ratelimit-remaining", &limited.remaining.to_string()),
        ],
    )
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
    let Some(analytics) = state.analytics.clone() else { return };
    let source_label = match source {
        super::ToolSource::WebWidget => "web-widget",
        super::ToolSource::AgentApi => "agent-api",
    };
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
            at: now,
        });
    }
    tokio::spawn(async move {
        if let Err(error) = analytics.capture_boxed(events).await {
            eprintln!("{USAGE_EVENT} tracking: {error}");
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
