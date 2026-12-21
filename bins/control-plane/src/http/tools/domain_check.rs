//! `POST /api/tools/domain-check`: custom-domain / SSL / CAA readiness (advice only, no egress).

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

use super::domain_advice::{DomainAdvice, advise};
use super::rate_limit::IpRateLimiter;
use super::{client_ip, json_response, tool_source};
use crate::state::{AppState, Stores};

pub(super) const LARGEST_BODY: usize = 4_096;

static LIMITER: LazyLock<IpRateLimiter> = LazyLock::new(IpRateLimiter::new);

const EVENT: &str = "weft_tool_domain_check";

const SCHEMA_HINT: &str = r#"{
  "type": "object",
  "required": ["domain"],
  "properties": {
    "domain": {
      "type": "string",
      "minLength": 1,
      "maxLength": 253,
      "description": "Custom hostname, e.g. www.shop.example"
    }
  }
}"#;

#[derive(Serialize)]
struct Answer<'a> {
    #[serde(flatten)]
    advice: &'a DomainAdvice,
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

    let domain = match validate(&parsed) {
        Ok(domain) => domain,
        Err(failure) => return json_response(StatusCode::BAD_REQUEST, failure, &[]),
    };

    let advice = match advise(&domain) {
        Ok(advice) => advice,
        Err(error) => {
            return json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": error,
                    "fields": { "domain": error },
                    "schema": schema_value(),
                }),
                &[],
            );
        }
    };

    let source = tool_source(&headers);
    let user_agent = headers.get(axum::http::header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
    track(&state, &advice, source, user_agent);

    json_response(
        StatusCode::OK,
        Answer { advice: &advice, source },
        &[
            ("x-ratelimit-limit", &limited.limit.to_string()),
            ("x-ratelimit-remaining", &limited.remaining.to_string()),
        ],
    )
}

fn schema_value() -> Value {
    serde_json::from_str(SCHEMA_HINT).unwrap_or_else(|_| json!({}))
}

fn validate(body: &Value) -> Result<String, Value> {
    let Some(object) = body.as_object() else {
        return Err(json!({
            "error": "Body must be a JSON object.",
            "schema": schema_value(),
        }));
    };
    match object.get("domain").and_then(Value::as_str) {
        Some(text) if !text.trim().is_empty() && text.len() <= 253 => Ok(text.to_owned()),
        _ => Err(json!({
            "error": "Invalid domain-check input.",
            "fields": { "domain": "must be a non-empty string ≤ 253 characters" },
            "schema": schema_value(),
        })),
    }
}

fn track<S: Stores>(state: &AppState<S>, advice: &DomainAdvice, source: super::ToolSource, user_agent: &str) {
    let Some(analytics) = state.analytics.clone() else { return };
    let source_label = match source {
        super::ToolSource::WebWidget => "web-widget",
        super::ToolSource::AgentApi => "agent-api",
    };
    // Never send the caller's domain to PostHog — only structural flags.
    let event = Captured {
        event: EVENT.to_owned(),
        distinct_id: format!("tool:{source_label}"),
        properties: BTreeMap::from([
            ("product".to_owned(), APP.to_owned()),
            ("source".to_owned(), source_label.to_owned()),
            ("user_agent".to_owned(), user_agent.chars().take(512).collect()),
            ("apex".to_owned(), advice.apex.to_string()),
            ("can_have_public_certificate".to_owned(), advice.can_have_public_certificate.to_string()),
            ("dns_type".to_owned(), advice.recommended.dns.kind.to_owned()),
        ]),
        at: state.clock.now(),
    };
    tokio::spawn(async move {
        if let Err(error) = analytics.capture_boxed(vec![event]).await {
            eprintln!("{EVENT} tracking: {error}");
        }
    });
}
