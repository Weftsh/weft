//! `POST /api/tools/domain-check`: custom-domain / SSL / CAA readiness (advice only, no egress).

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::Serialize;
use serde_json::{Value, json};
use weft_adapter_posthog::APP;
use weft_domain::{Captured, OurDomains, Outside, Property};

use super::domain_advice::{DomainAdvice, advise};
use super::{counted_in, json_response, source_label, tool_source};
use crate::state::{AppState, Stores};

pub(super) const LARGEST_BODY: usize = 4_096;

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

    let ours = OurDomains { platform: &state.domains.platform, previews: &state.domains.previews };
    let advice = match advise(&domain, ours, state.names_published.load(Ordering::Relaxed)) {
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

    json_response(StatusCode::OK, Answer { advice: &advice, source }, &[])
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
    let Some(analytics) = counted_in(state, source) else { return };
    let source_label = source_label(source);
    let agent = Property::outside(Outside::UserAgent, user_agent.chars().take(512).collect::<String>());
    // Never send the caller's domain to PostHog — only structural flags.
    let event = Captured {
        event: EVENT.to_owned(),
        distinct_id: format!("tool:{source_label}"),
        properties: BTreeMap::from([
            ("product".to_owned(), APP.into()),
            ("source".to_owned(), source_label.into()),
            ("user_agent".to_owned(), agent),
            ("apex".to_owned(), advice.apex.into()),
            ("can_have_public_certificate".to_owned(), advice.can_have_public_certificate.into()),
            ("dns_type".to_owned(), advice.recommended.dns.kind.into()),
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
