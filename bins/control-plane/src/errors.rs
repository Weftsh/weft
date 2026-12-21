//! Error tracking (PostHog's `$exception`): the control plane's panics and its 5xx answers go to PostHog labeled
//! `source: weft-backend`, and the dashboard's browser errors, posted to `/v1/client-errors`, labeled
//! `source: weft-frontend` and `surface: dashboard`. Off unless the operator set a PostHog key, as product analytics
//! are (decision 0028). What is sent names the error, where in our code it happened, and the route's pattern; never
//! a request's body, headers, query string, or a person's name or login.

use std::collections::BTreeMap;
use std::panic::PanicHookInfo;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use weft_adapter_posthog::{
    BACKEND, EXCEPTION, EXCEPTION_LIST, FRONTEND, LANG_JAVASCRIPT, LANG_RUST, PostHog, exception_list,
};
use weft_domain::{Captured, Timestamp};

use crate::state::{AppState, Stores};

/// Where the dashboard posts its browser errors: same origin, so the dashboard's strict policy allows it.
pub(crate) const CLIENT_ERRORS: &str = "/v1/client-errors";

/// The largest browser error report read: a type, a message, a stack and a page, each held to its own length.
const LARGEST_REPORT: usize = 16 * 1024;
/// How many browser errors one control plane forwards a minute, so a flood of them costs PostHog little.
const CLIENT_ERRORS_A_MINUTE: u32 = 60;
/// How many 5xx answers one control plane reports a minute.
const SERVER_ERRORS_A_MINUTE: u32 = 60;
/// How long a panic's report may take: the process is dying, and its own panic message must still be printed.
const PANIC_LIMIT: Duration = Duration::from_secs(3);

const TYPE_MAX: usize = 200;
const VALUE_MAX: usize = 1000;
const STACK_MAX: usize = 8000;
const PATH_MAX: usize = 200;

/// A count of events in the minute under way.
#[derive(Debug, Default)]
struct PerMinute {
    minute: AtomicU32,
    count: AtomicU32,
}

// The minute is kept in seconds / 60 modulo 2^32, which only has to tell one minute from the next.
#[allow(clippy::cast_possible_truncation)]
fn minute_of(now: Timestamp) -> u32 {
    ((now.as_millis() / 60_000) % (1 << 32)) as u32
}

impl PerMinute {
    /// Counts one more at `now`; answers whether it is within `most` this minute.
    fn allow(&self, most: u32, now: Timestamp) -> bool {
        let minute = minute_of(now);
        if self.minute.swap(minute, Ordering::Relaxed) != minute {
            self.count.store(0, Ordering::Relaxed);
        }
        self.count.fetch_add(1, Ordering::Relaxed) < most
    }
}

static CLIENT_ERRORS_SEEN: PerMinute = PerMinute { minute: AtomicU32::new(0), count: AtomicU32::new(0) };
static SERVER_ERRORS_SEEN: PerMinute = PerMinute { minute: AtomicU32::new(0), count: AtomicU32::new(0) };

fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

/// What an `$exception` says beyond its type and message.
struct Detail<'a> {
    handled: bool,
    /// Cymbal `CustomFrame.lang`: `"rust"` for the control plane, `"javascript"` for the dashboard.
    lang: &'a str,
    frames: &'a [(&'a str, String)],
    properties: &'a [(&'a str, String)],
}

/// An `$exception` event under `distinct_id`, with `source` and the rest of `detail`.
fn exception(
    distinct_id: &str,
    source: &str,
    kind: &str,
    value: &str,
    detail: &Detail<'_>,
    at: Timestamp,
) -> Captured {
    let mut all = BTreeMap::from([
        (EXCEPTION_LIST.to_owned(), exception_list(kind, value, detail.handled, detail.lang, detail.frames)),
        ("$exception_type".to_owned(), kind.to_owned()),
        ("$exception_message".to_owned(), value.to_owned()),
        ("source".to_owned(), source.to_owned()),
    ]);
    for (key, value) in detail.properties {
        all.insert((*key).to_owned(), value.clone());
    }
    Captured { event: EXCEPTION.to_owned(), distinct_id: distinct_id.to_owned(), properties: all, at }
}

/// Reports every panic from here on to PostHog at `host` with `key`, labeled `source: weft-backend`, before the
/// hook that was set before prints it. Best effort: a short wait, and nothing in the hook may panic itself.
pub fn report_panics(host: &str, key: &str) {
    let posthog = PostHog::new(host, key);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let event = panic_event(info, Timestamp::from_millis(now_millis()));
            let _ = posthog.send_blocking(&[event], PANIC_LIMIT);
        }));
        before(info);
    }));
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
}

/// The `$exception` for a panic: its message, and the file and line it happened at.
fn panic_event(info: &PanicHookInfo<'_>, at: Timestamp) -> Captured {
    let message = info
        .payload()
        .downcast_ref::<&str>()
        .map(|m| (*m).to_owned())
        .or_else(|| info.payload().downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panicked".to_owned());
    let place = info.location().map_or_else(String::new, |l| format!("{}:{}", l.file(), l.line()));
    let thread = std::thread::current().name().unwrap_or("unnamed").to_owned();
    panic_captured(&message, &place, &thread, at)
}

/// The `$exception` for a panic that said `message` at `place`, on `thread`.
fn panic_captured(message: &str, place: &str, thread: &str, at: Timestamp) -> Captured {
    exception(
        BACKEND,
        BACKEND,
        "panic",
        &cut(message, VALUE_MAX),
        &Detail {
            handled: false,
            lang: LANG_RUST,
            frames: &[("panic", place.to_owned())],
            properties: &[("location", place.to_owned()), ("thread", thread.to_owned())],
        },
        at,
    )
}

/// Marks a 5xx that `report_server_errors` already sent, so an outer `.layer` and an inner `.route_layer`
/// of the same middleware do not double-report (MatchedPath is only set for `route_layer`).
#[derive(Clone, Copy)]
struct ServerErrorReported;

/// Wraps every route: an answer of 500 or more is an `$exception` labeled `source: weft-backend`, with the method,
/// the route's pattern (never the path as asked, which can carry names) and the status. Sent on the side.
pub(crate) async fn report_server_errors<S: Stores>(
    State(state): State<AppState<S>>,
    request: Request,
    next: Next,
) -> Response {
    let method = request.method().as_str().to_owned();
    let path = request.uri().path().to_owned();
    // Available when this middleware is a `route_layer` (after the router matched); absent for an outer `.layer`.
    let matched = request.extensions().get::<MatchedPath>().map(|m| m.as_str().to_owned());
    let mut response = next.run(request).await;
    let status = response.status();
    if !status.is_server_error() {
        return response;
    }
    if response.extensions().get::<ServerErrorReported>().is_some() {
        return response;
    }
    let Some(analytics) = state.analytics.clone() else { return response };
    let now = state.clock.now();
    if !SERVER_ERRORS_SEEN.allow(SERVER_ERRORS_A_MINUTE, now) {
        return response;
    }
    // Contract template first, then Axum's matched template (internal `/v1/...` agent routes), then a coarse kind.
    let route = weft_contracts::operations::operation_for(&method, &path)
        .map(|op| op.path.to_owned())
        .or(matched)
        .unwrap_or_else(|| route_kind(&path).to_owned());
    let code = status.as_u16();
    let event = exception(
        BACKEND,
        BACKEND,
        &format!("HTTP {code}"),
        &format!("{method} {route} answered {code}"),
        &Detail {
            handled: true,
            lang: LANG_RUST,
            frames: &[("route", format!("{method} {route}"))],
            properties: &[
                ("method", method),
                ("route", route),
                ("status", code.to_string()),
                ("handled_by", "http".to_owned()),
            ],
        },
        now,
    );
    response.extensions_mut().insert(ServerErrorReported);
    tokio::spawn(async move {
        if let Err(error) = analytics.capture_boxed(vec![event]).await {
            eprintln!("error tracking: {error}");
        }
    });
    response
}

/// What a path outside the contract is, without the path itself.
fn route_kind(path: &str) -> &'static str {
    if path.starts_with("/v1/") { "/v1/*" } else { "dashboard" }
}

/// A browser error as the dashboard posts it.
#[derive(Debug, Default, Deserialize)]
struct ClientError {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    stack: String,
    #[serde(default)]
    path: String,
}

/// Whether a request came from a page on this control plane: a browser says so in `Sec-Fetch-Site`, and sends
/// `Origin` with a POST. A request with neither is no browser's and is refused too.
pub(crate) fn same_origin(headers: &HeaderMap, public_url: &str) -> bool {
    if let Some(site) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        return site == "same-origin";
    }
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else { return false };
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or_default();
    let origin_host = origin.split_once("://").map(|(_, rest)| rest).unwrap_or_default();
    (!host.is_empty() && origin_host.eq_ignore_ascii_case(host))
        || origin.trim_end_matches('/').eq_ignore_ascii_case(public_url.trim_end_matches('/'))
}

/// `POST /v1/client-errors`: one unhandled error from the dashboard's browser, forwarded to PostHog as an
/// `$exception` labeled `source: weft-frontend` and `surface: dashboard`. No credential: an error can happen on
/// any page. Answers 204 when taken, 403 from another site, 413 when too large, 400 when not a report, and 429
/// past the minute's count.
pub(crate) async fn client_error<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !same_origin(&headers, &state.public_url) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if body.len() > LARGEST_REPORT {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    let Ok(report) = serde_json::from_slice::<ClientError>(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if report.message.trim().is_empty() && report.kind.trim().is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let now = state.clock.now();
    if !CLIENT_ERRORS_SEEN.allow(CLIENT_ERRORS_A_MINUTE, now) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    if let Some(analytics) = state.analytics.clone() {
        let kind =
            if report.kind.trim().is_empty() { "Error".to_owned() } else { cut(&report.kind, TYPE_MAX) };
        let message = cut(&report.message, VALUE_MAX);
        let stack = cut(&report.stack, STACK_MAX);
        // The page's path alone: a query string can carry a token or an address.
        let page = cut(report.path.split(['?', '#']).next().unwrap_or_default(), PATH_MAX);
        let event = exception(
            FRONTEND,
            FRONTEND,
            &kind,
            &message,
            &Detail {
                handled: false,
                lang: LANG_JAVASCRIPT,
                frames: &[("page", page.clone())],
                properties: &[("surface", "dashboard".to_owned()), ("path", page), ("stack", stack)],
            },
            now,
        );
        tokio::spawn(async move {
            if let Err(error) = analytics.capture_boxed(vec![event]).await {
                eprintln!("error tracking: {error}");
            }
        });
    }
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
#[path = "errors_tests.rs"]
mod tests;
