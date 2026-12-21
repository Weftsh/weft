//! `POST /api/tools/vps-size`: recommend a DigitalOcean droplet and Weft monthly cost.

use std::collections::BTreeMap;
use std::sync::LazyLock;
use std::time::Instant;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::Serialize;
use serde_json::{Value, json};
use weft_adapter_posthog::APP;
use weft_domain::Captured;

use super::rate_limit::IpRateLimiter;
use super::vps_calc::{Database, Framework, NormalizedInput, VpsResult, calculate as calc};
use super::{client_ip, json_response, tool_source};
use crate::state::{AppState, Stores};

pub(super) const LARGEST_BODY: usize = 8_192;

static LIMITER: LazyLock<IpRateLimiter> = LazyLock::new(IpRateLimiter::new);

const EVENT: &str = "weft_tool_vps_size";

const SCHEMA_HINT: &str = r#"{
  "type": "object",
  "required": ["framework", "productions"],
  "properties": {
    "framework": { "enum": ["next", "node", "static", "dockerfile", "other"] },
    "productions": { "type": "integer", "minimum": 1, "maximum": 100 },
    "previews": { "type": "integer", "minimum": 0, "maximum": 500 },
    "monthly_bandwidth_gb": { "type": "number", "minimum": 0, "maximum": 10000000 },
    "database": { "enum": ["none", "managed-postgres"] }
  }
}"#;

#[derive(Serialize)]
struct Answer<'a> {
    #[serde(flatten)]
    result: &'a VpsResult,
    source: super::ToolSource,
}

pub(super) async fn size<S: Stores>(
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

    let input = match validate(&parsed) {
        Ok(input) => input,
        Err(failure) => return json_response(StatusCode::BAD_REQUEST, failure, &[]),
    };

    let result = calc(input);
    let source = tool_source(&headers);
    let user_agent = headers.get(axum::http::header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
    track(&state, &result, source, user_agent);

    json_response(
        StatusCode::OK,
        Answer { result: &result, source },
        &[
            ("x-ratelimit-limit", &limited.limit.to_string()),
            ("x-ratelimit-remaining", &limited.remaining.to_string()),
        ],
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
    let framework = match object.get("framework").and_then(Value::as_str) {
        Some("next") => Framework::Next,
        Some("node") => Framework::Node,
        Some("static") => Framework::Static,
        Some("dockerfile") => Framework::Dockerfile,
        Some("other") => Framework::Other,
        _ => {
            fields.insert("framework".into(), json!("must be next, node, static, dockerfile, or other"));
            Framework::Other
        }
    };
    let productions = match object.get("productions").and_then(Value::as_u64) {
        Some(n) if (1..=100).contains(&n) => n as u32,
        _ => {
            fields.insert("productions".into(), json!("must be an integer from 1 to 100"));
            0
        }
    };
    let previews = match object.get("previews") {
        None => Some(0),
        Some(Value::Number(n)) => n.as_u64().filter(|n| *n <= 500).map(|n| n as u32),
        _ => None,
    };
    if object.get("previews").is_some() && previews.is_none() {
        fields.insert("previews".into(), json!("must be an integer from 0 to 500"));
    }
    let monthly_bandwidth_gb = match object.get("monthly_bandwidth_gb") {
        None => Some(0.0),
        Some(Value::Number(n)) => n.as_f64().filter(|n| n.is_finite() && *n >= 0.0 && *n <= 10_000_000.0),
        _ => None,
    };
    if object.get("monthly_bandwidth_gb").is_some() && monthly_bandwidth_gb.is_none() {
        fields.insert("monthly_bandwidth_gb".into(), json!("must be a number from 0 to 10000000"));
    }
    let database = match object.get("database") {
        None => Database::None,
        Some(Value::String(s)) => match s.as_str() {
            "none" => Database::None,
            "managed-postgres" => Database::ManagedPostgres,
            _ => {
                fields.insert("database".into(), json!("must be none or managed-postgres"));
                Database::None
            }
        },
        _ => {
            fields.insert("database".into(), json!("must be none or managed-postgres"));
            Database::None
        }
    };
    if !fields.is_empty() {
        return Err(json!({
            "error": "Invalid VPS sizing input.",
            "fields": fields,
            "schema": schema_value(),
        }));
    }
    Ok(NormalizedInput {
        framework,
        productions,
        previews: previews.unwrap_or(0),
        monthly_bandwidth_gb: monthly_bandwidth_gb.unwrap_or(0.0),
        database,
    })
}

fn track<S: Stores>(state: &AppState<S>, result: &VpsResult, source: super::ToolSource, user_agent: &str) {
    let Some(analytics) = state.analytics.clone() else { return };
    let source_label = match source {
        super::ToolSource::WebWidget => "web-widget",
        super::ToolSource::AgentApi => "agent-api",
    };
    let event = Captured {
        event: EVENT.to_owned(),
        distinct_id: format!("tool:{source_label}"),
        properties: BTreeMap::from([
            ("product".to_owned(), APP.to_owned()),
            ("source".to_owned(), source_label.to_owned()),
            ("user_agent".to_owned(), user_agent.chars().take(512).collect()),
            ("framework".to_owned(), format!("{:?}", result.input.framework).to_ascii_lowercase()),
            ("productions".to_owned(), result.input.productions.to_string()),
            ("droplet_slug".to_owned(), result.droplet.slug.to_owned()),
            ("total_usd".to_owned(), result.total_usd.to_string()),
        ]),
        at: state.clock.now(),
    };
    tokio::spawn(async move {
        if let Err(error) = analytics.capture_boxed(vec![event]).await {
            eprintln!("{EVENT} tracking: {error}");
        }
    });
}
