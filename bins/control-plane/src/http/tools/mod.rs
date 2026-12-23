//! Keyless marketing tools on weft.sh (`POST /api/tools/*`), served by this control plane and
//! proxied from Caddy on the marketing host (and from `mcp.weft.sh` for MCP keyless tools,
//! decision 0213). No credential; CORS open; each visitor held to a rate, in one layer in front of every tool
//! (`within_rate`).

mod dockerfile_gen;
mod domain_advice;
mod domain_check;
mod nextjs_dockerfile;
mod savings_calc;
mod savings_rates;
mod vercel_json;
mod vercel_savings;
mod vps_calc;
mod vps_rates;
mod vps_size;

use std::sync::Arc;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde::Serialize;
use serde_json::json;

use crate::analytics::Capture;
use crate::errors::because;
use crate::state::{AppState, Stores};
use crate::visitors::Visitor;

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

/// How often a visitor may ask one tool, in a minute and all at once.
const A_MINUTE: u32 = 30;

/// Routes for keyless weft.sh / mcp.weft.sh tools (no token). Every tool goes before the layer that holds visitors to a
/// rate, which covers no route added after it: `cargo xtask check` refuses one.
pub(super) fn routes<S: Stores>(state: &AppState<S>) -> Router<AppState<S>> {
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
        .route_layer(middleware::from_fn_with_state(state.clone(), within_rate::<S>))
}

/// Holds each visitor to a tool's rate, before anything of its request is read. A preflight asks nothing of a tool.
async fn within_rate<S: Stores>(State(state): State<AppState<S>>, request: Request, next: Next) -> Response {
    if request.method() == Method::OPTIONS {
        return next.run(request).await;
    }
    let visitor = Visitor(state.visitors.address(request.extensions(), request.headers()));
    let taken = state.visitors.take(request.uri().path(), visitor, A_MINUTE, state.clock.now());
    let (mut response, left) = match taken {
        Ok(left) => (next.run(request).await, left),
        Err(wait) => {
            let refused = json!({
                "error": "Too many requests. Retry after the Retry-After seconds.",
                "code": "rate_limited"
            });
            (json_response(StatusCode::TOO_MANY_REQUESTS, refused, &[("retry-after", &wait.to_string())]), 0)
        }
    };
    let headers = response.headers_mut();
    headers.insert("x-ratelimit-limit", HeaderValue::from(A_MINUTE));
    headers.insert("x-ratelimit-remaining", HeaderValue::from(left));
    response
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
        Err(error) => because(
            &error,
            (StatusCode::INTERNAL_SERVER_ERROR, headers, b"{\"error\":\"encode failed\"}".to_vec()),
        ),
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
#[path = "rate_tests.rs"]
mod rate_tests;

#[cfg(test)]
#[path = "counting_tests.rs"]
mod counting_tests;
