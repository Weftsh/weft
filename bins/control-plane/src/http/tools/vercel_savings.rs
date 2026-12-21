//! `POST /api/tools/vercel-savings`: Vercel Pro vs Weft + DigitalOcean estimate.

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
use super::savings_calc::{NormalizedInput, SavingsResult, calculate as calc};
use super::{client_ip, json_response, tool_source};
use crate::state::{AppState, Stores};

pub(super) const LARGEST_BODY: usize = 8_192;

static LIMITER: LazyLock<IpRateLimiter> = LazyLock::new(IpRateLimiter::new);

const EVENT: &str = "weft_tool_vercel_savings";

const SCHEMA_HINT: &str = r#"{
  "type": "object",
  "required": ["team_seats", "monthly_bandwidth_gb"],
  "properties": {
    "team_seats": { "type": "integer", "minimum": 1, "maximum": 10000 },
    "monthly_bandwidth_gb": { "type": "number", "minimum": 0, "maximum": 10000000 },
    "function_gb_hours": { "type": "number", "minimum": 0, "maximum": 10000000 },
    "function_invocations": { "type": "integer", "minimum": 0, "maximum": 1000000000000 },
    "image_optimizations": { "type": "integer", "minimum": 0, "maximum": 1000000000 },
    "build_minutes": { "type": "number", "minimum": 0, "maximum": 1000000 },
    "server_count": { "type": "integer", "minimum": 1, "maximum": 10000 }
  }
}"#;

#[derive(Serialize)]
struct Answer<'a> {
    #[serde(flatten)]
    result: &'a SavingsResult,
    source: super::ToolSource,
}

pub(super) async fn calculate<S: Stores>(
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
    let team_seats = match ranged_u32(object.get("team_seats"), 1, 10_000) {
        Some(n) => n,
        None => {
            fields.insert("team_seats".into(), json!("must be an integer from 1 to 10000"));
            0
        }
    };
    let monthly_bandwidth_gb = match ranged_f64(object.get("monthly_bandwidth_gb"), 0.0, 10_000_000.0) {
        Some(n) => n,
        None => {
            fields.insert("monthly_bandwidth_gb".into(), json!("must be a number from 0 to 10000000"));
            0.0
        }
    };
    let function_gb_hours = optional_ranged_f64(object.get("function_gb_hours"), 0.0, 10_000_000.0);
    if object.get("function_gb_hours").is_some() && function_gb_hours.is_none() {
        fields.insert("function_gb_hours".into(), json!("must be a number from 0 to 10000000"));
    }
    let function_invocations = optional_ranged_u64(object.get("function_invocations"), 0, 1_000_000_000_000);
    if object.get("function_invocations").is_some() && function_invocations.is_none() {
        fields.insert("function_invocations".into(), json!("must be an integer from 0 to 1000000000000"));
    }
    let image_optimizations = optional_ranged_u64(object.get("image_optimizations"), 0, 1_000_000_000);
    if object.get("image_optimizations").is_some() && image_optimizations.is_none() {
        fields.insert("image_optimizations".into(), json!("must be an integer from 0 to 1000000000"));
    }
    let build_minutes = optional_ranged_f64(object.get("build_minutes"), 0.0, 1_000_000.0);
    if object.get("build_minutes").is_some() && build_minutes.is_none() {
        fields.insert("build_minutes".into(), json!("must be a number from 0 to 1000000"));
    }
    let server_count = match object.get("server_count") {
        None => Some(None),
        Some(_) => match ranged_u32(object.get("server_count"), 1, 10_000) {
            Some(n) => Some(Some(n)),
            None => {
                fields.insert("server_count".into(), json!("must be an integer from 1 to 10000"));
                None
            }
        },
    };
    if !fields.is_empty() {
        return Err(json!({
            "error": "Invalid savings input.",
            "fields": fields,
            "schema": schema_value(),
        }));
    }
    Ok(NormalizedInput {
        team_seats,
        monthly_bandwidth_gb,
        function_gb_hours: function_gb_hours.unwrap_or(0.0),
        function_invocations: function_invocations.unwrap_or(0) as f64,
        image_optimizations: image_optimizations.unwrap_or(0) as f64,
        build_minutes: build_minutes.unwrap_or(0.0),
        server_count: server_count.unwrap_or(None),
    })
}

fn ranged_u32(value: Option<&Value>, min: u32, max: u32) -> Option<u32> {
    match value? {
        Value::Number(n) => {
            n.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| (min..=max).contains(n))
        }
        _ => None,
    }
}

fn optional_ranged_u64(value: Option<&Value>, min: u64, max: u64) -> Option<u64> {
    match value {
        None => Some(min),
        Some(Value::Number(n)) => n.as_u64().filter(|n| (min..=max).contains(n)),
        Some(_) => None,
    }
}

fn ranged_f64(value: Option<&Value>, min: f64, max: f64) -> Option<f64> {
    match value? {
        Value::Number(n) => n.as_f64().filter(|n| n.is_finite() && *n >= min && *n <= max),
        _ => None,
    }
}

fn optional_ranged_f64(value: Option<&Value>, min: f64, max: f64) -> Option<f64> {
    match value {
        None => Some(min),
        Some(Value::Number(n)) => n.as_f64().filter(|n| n.is_finite() && *n >= min && *n <= max),
        Some(_) => None,
    }
}

fn track<S: Stores>(
    state: &AppState<S>,
    result: &SavingsResult,
    source: super::ToolSource,
    user_agent: &str,
) {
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
            ("team_seats".to_owned(), result.input.team_seats.to_string()),
            ("monthly_bandwidth_gb".to_owned(), result.input.monthly_bandwidth_gb.to_string()),
            ("savings_monthly_usd".to_owned(), result.savings.monthly_usd.to_string()),
        ]),
        at: state.clock.now(),
    };
    tokio::spawn(async move {
        if let Err(error) = analytics.capture_boxed(vec![event]).await {
            eprintln!("{EVENT} tracking: {error}");
        }
    });
}
