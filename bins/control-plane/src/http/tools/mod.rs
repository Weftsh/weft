//! Keyless marketing tools on weft.sh (`POST /api/tools/*`), served by this control plane and
//! proxied from Caddy on the marketing host (and from `mcp.weft.sh` for MCP keyless tools,
//! decision 0213). No credential; CORS open; IP rate-limited.

mod dockerfile_gen;
mod domain_advice;
mod domain_check;
mod nextjs_dockerfile;
mod rate_limit;
mod savings_calc;
mod savings_rates;
mod vercel_json;
mod vercel_savings;
mod vps_calc;
mod vps_rates;
mod vps_size;

use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde::Serialize;

use crate::analytics::Capture;
use crate::state::{AppState, Stores};

pub(super) const VERCEL_JSON_CHECK: &str = "/api/tools/vercel-json-check";
pub(super) const VERCEL_SAVINGS: &str = "/api/tools/vercel-savings";
pub(super) const VPS_SIZE: &str = "/api/tools/vps-size";
pub(super) const DOMAIN_CHECK: &str = "/api/tools/domain-check";
pub(super) const NEXTJS_DOCKERFILE: &str = "/api/tools/nextjs-dockerfile";

/// The largest body a keyless tool takes: a whole vercel.json.
pub(super) const LARGEST_BODY: usize = vercel_json::LARGEST_BODY;
const _: () = assert!(
    vercel_savings::LARGEST_BODY <= LARGEST_BODY
        && vps_size::LARGEST_BODY <= LARGEST_BODY
        && domain_check::LARGEST_BODY <= LARGEST_BODY
        && nextjs_dockerfile::LARGEST_BODY <= LARGEST_BODY
);

/// The largest body the tool at `path` takes.
pub(super) fn largest_body(path: &str) -> usize {
    match path {
        VERCEL_SAVINGS => vercel_savings::LARGEST_BODY,
        VPS_SIZE => vps_size::LARGEST_BODY,
        DOMAIN_CHECK => domain_check::LARGEST_BODY,
        NEXTJS_DOCKERFILE => nextjs_dockerfile::LARGEST_BODY,
        _ => LARGEST_BODY,
    }
}

const ALLOW_HEADERS: &str = "content-type, x-weft-tool-source";

/// Routes for keyless weft.sh / mcp.weft.sh tools (no token).
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route(
            VERCEL_JSON_CHECK,
            post(vercel_json::check::<S>)
                .options(preflight)
                .layer(axum::extract::DefaultBodyLimit::max(vercel_json::LARGEST_BODY)),
        )
        .route(
            VERCEL_SAVINGS,
            post(vercel_savings::calculate::<S>)
                .options(preflight)
                .layer(axum::extract::DefaultBodyLimit::max(vercel_savings::LARGEST_BODY)),
        )
        .route(
            VPS_SIZE,
            post(vps_size::size::<S>)
                .options(preflight)
                .layer(axum::extract::DefaultBodyLimit::max(vps_size::LARGEST_BODY)),
        )
        .route(
            DOMAIN_CHECK,
            post(domain_check::check::<S>)
                .options(preflight)
                .layer(axum::extract::DefaultBodyLimit::max(domain_check::LARGEST_BODY)),
        )
        .route(
            NEXTJS_DOCKERFILE,
            post(nextjs_dockerfile::generate_handler::<S>)
                .options(preflight)
                .layer(axum::extract::DefaultBodyLimit::max(nextjs_dockerfile::LARGEST_BODY)),
        )
}

async fn preflight() -> Response {
    let mut headers = HeaderMap::new();
    cors_headers(&mut headers);
    (StatusCode::NO_CONTENT, headers).into_response()
}

fn cors_headers(headers: &mut HeaderMap) {
    headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("POST, OPTIONS"));
    headers.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static(ALLOW_HEADERS));
    headers.insert(header::ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("86400"));
}

fn json_response(status: StatusCode, body: impl Serialize, extra: &[(&str, &str)]) -> Response {
    let mut headers = HeaderMap::new();
    cors_headers(&mut headers);
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json; charset=utf-8"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    for (name, value) in extra {
        if let (Ok(name), Ok(value)) = (HeaderName::from_bytes(name.as_bytes()), HeaderValue::from_str(value))
        {
            headers.insert(name, value);
        }
    }
    match serde_json::to_vec(&body) {
        Ok(bytes) => (status, headers, bytes).into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, headers, b"{\"error\":\"encode failed\"}".to_vec())
            .into_response(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum ToolSource {
    AgentApi,
    WebWidget,
    McpKeyless,
    /// Our own look at what a deploy put live (`web/site/tests/live.mjs`): answered as anyone is, and not counted.
    LiveLook,
}

fn source_label(source: ToolSource) -> &'static str {
    match source {
        ToolSource::WebWidget => "web-widget",
        ToolSource::AgentApi => "agent-api",
        ToolSource::McpKeyless => "mcp-keyless",
        ToolSource::LiveLook => "live-look",
    }
}

fn tool_source(headers: &HeaderMap) -> ToolSource {
    let header = headers
        .get("x-weft-tool-source")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_ascii_lowercase());
    match header.as_deref() {
        Some("web-widget") => ToolSource::WebWidget,
        Some("mcp-keyless") => ToolSource::McpKeyless,
        Some("live-look") => ToolSource::LiveLook,
        _ => ToolSource::AgentApi,
    }
}

/// Where a tool's use by `source` is counted: nowhere without analytics, nor when it is nobody's use (decision 0211).
fn counted_in<S: Stores>(state: &AppState<S>, source: ToolSource) -> Option<Arc<dyn Capture>> {
    state.analytics.clone().filter(|_| source != ToolSource::LiveLook)
}

/// Requests counted by the address they come from, before what they say is read.
pub(super) struct AddressRate(rate_limit::IpRateLimiter);

impl AddressRate {
    pub(super) fn a_minute(requests: u32) -> Self {
        Self(rate_limit::IpRateLimiter::a_minute(requests))
    }

    /// Counts one more request, or says how many seconds its sender has to wait to send another.
    pub(super) fn wait(&self, headers: &HeaderMap) -> Option<u64> {
        let counted = self.0.take(&client_ip(headers), std::time::Instant::now());
        (!counted.allowed).then_some(counted.retry_after_seconds)
    }
}

fn client_ip(headers: &HeaderMap) -> String {
    if let Some(forwarded) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok())
        && let Some(first) = forwarded.split(',').next().map(str::trim).filter(|s| !s.is_empty())
    {
        return first.to_owned();
    }
    if let Some(real) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()).map(str::trim)
        && !real.is_empty()
    {
        return real.to_owned();
    }
    "unknown".to_owned()
}

#[cfg(test)]
#[path = "vercel_json_tests.rs"]
mod vercel_json_tests;

#[cfg(test)]
#[path = "vercel_savings_tests.rs"]
mod vercel_savings_tests;

#[cfg(test)]
#[path = "vps_size_tests.rs"]
mod vps_size_tests;

#[cfg(test)]
#[path = "domain_check_tests.rs"]
mod domain_check_tests;

#[cfg(test)]
#[path = "nextjs_dockerfile_tests.rs"]
mod nextjs_dockerfile_tests;

#[cfg(test)]
#[path = "counting_tests.rs"]
mod counting_tests;
