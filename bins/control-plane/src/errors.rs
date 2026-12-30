//! Error tracking (PostHog's `$exception`): the control plane's panics and its 5xx answers go to PostHog labeled
//! `source: weft-backend`, and the dashboard's browser errors, posted to `/v1/client-errors`, labeled
//! `source: weft-frontend` and `surface: dashboard`. Off unless the operator set a PostHog key, as product analytics
//! are (decision 0028). What is sent names the error, where in our code it happened, and the route's pattern, and of a
//! failure in the database its kind (decision 0244), never its words, which can name a row or an address; nor
//! a request's body, headers, query string, or a person's name or login. Those words are in the line a 5xx writes in
//! the control plane's own log, key or no key, which has the same request id.

use std::collections::BTreeMap;
use std::panic::PanicHookInfo;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{MatchedPath, Request, State};
use axum::http::{Extensions, HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use weft_adapter_crypto::sha256_hex;
use weft_adapter_postgres::Trouble;
use weft_adapter_posthog::{
    BACKEND, EXCEPTION, EXCEPTION_LIST, FRONTEND, LANG_JAVASCRIPT, LANG_RUST, PostHog, exception_list,
};
use weft_application::PlanError;
use weft_domain::{Captured, Outside, Property, Timestamp, rate_key};
use weft_reach::Trust;

use crate::http::page_at;
use crate::quotas::Quota;
use crate::state::{AppState, Stores};

/// Where the dashboard posts its browser errors: same origin, so the dashboard's strict policy allows it.
pub(crate) const CLIENT_ERRORS: &str = "/v1/client-errors";

/// The largest browser error report read: a type, a message, a stack, a page and a code, each held to its own length.
const LARGEST_REPORT: usize = 16 * 1024;
/// How many browser errors are forwarded a minute, so a flood of them costs PostHog little: from each visitor
/// (`crate::visitors`), and from all of them on one control plane.
const BROWSER_ERRORS: Quota = Quota { what: "client-errors", each: 60, together: 300 };
/// How many 5xx answers one control plane reports a minute: of each route, so that one that fails for everybody hides
/// no other's, and of all of them.
const SERVER_ERRORS: Quota = Quota { what: "server-errors", each: 60, together: 300 };
/// How long a panic's report may take: the process is dying, and its own panic message must still be printed.
const PANIC_LIMIT: Duration = Duration::from_secs(3);

const TYPE_MAX: usize = 200;
const VALUE_MAX: usize = 1000;
const STACK_MAX: usize = 8000;
const PATH_MAX: usize = 200;
const CODE_MAX: usize = 100;

fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

/// What an `$exception` says beyond its type and message.
struct Detail<'a> {
    handled: bool,
    /// Cymbal `CustomFrame.lang`: `"rust"` for the control plane, `"javascript"` for the dashboard.
    lang: &'a str,
    frames: &'a [(&'a str, String)],
    properties: &'a [(&'a str, Property)],
}

/// Which failures are one error in PostHog (`$exception_fingerprint`): the same failure in the same place, so that an
/// error marked resolved opens again only when that failure comes back. Left out, PostHog guesses, and one error then
/// holds several failures. Each kind's is made of what is written beside its constructor, never of a query string, an
/// address, a name or a message as it stands, any of which would make a new error of every report. Changing what one
/// is made of makes every known error a new one, once.
struct Fingerprint(String);

impl Fingerprint {
    /// A panic: the file and line, which tell two in one file apart. Code that moves is a new error, once.
    fn panic(place: &str) -> Self {
        Self(format!("panic {place}"))
    }

    /// A 5xx: its method, its route's pattern, its status and, where there is a database, its cause.
    fn answer(method: &str, route: &str, status: u16, cause: Option<&str>) -> Self {
        Self(format!("{method} {route} {status} {}", cause.unwrap_or("-")))
    }

    /// A dashboard's error: its page, its type and, of a refused call (an `ApiError`), its status and code. Any other,
    /// and one from a dashboard older than these, has a hash of its message without the digits.
    fn browser(page: Option<&str>, kind: &str, message: &str, refused: Option<(u16, &str)>) -> Self {
        let page = page.unwrap_or("no page of ours");
        let what = refused.map_or_else(
            || sha256_hex(message.replace(|c: char| c.is_ascii_digit(), "").as_bytes()),
            |(status, code)| format!("{status} {code}"),
        );
        Self(format!("dashboard {page} {kind} {what}"))
    }
}

/// Text of an exception's, whoever wrote it.
fn told(text: impl Into<String>) -> Property {
    Property::outside(Outside::Exception, text)
}

/// An `$exception` event under `distinct_id`, one error with every other of its `fingerprint`, with `source` and the
/// rest of `detail`.
fn exception(
    distinct_id: &str,
    fingerprint: Fingerprint,
    source: &'static str,
    kind: &str,
    value: &str,
    detail: &Detail<'_>,
    at: Timestamp,
) -> Captured {
    let list = exception_list(kind, value, detail.handled, detail.lang, detail.frames);
    let mut all = BTreeMap::from([
        (EXCEPTION_LIST.to_owned(), told(list)),
        ("$exception_fingerprint".to_owned(), told(fingerprint.0)),
        ("$exception_type".to_owned(), told(kind)),
        ("$exception_message".to_owned(), told(value)),
        ("source".to_owned(), source.into()),
    ]);
    for (key, value) in detail.properties {
        all.insert((*key).to_owned(), value.clone());
    }
    Captured {
        event: EXCEPTION.to_owned(),
        distinct_id: distinct_id.to_owned(),
        properties: all,
        numbers: BTreeMap::new(),
        at,
    }
}

/// Reports every panic from here on to PostHog at `host` with `key`, labeled `source: weft-backend`, before the
/// hook that was set before prints it. Best effort: a short wait, and nothing in the hook may panic itself. It goes by
/// the authorities in `roots` with a `Trust` of its own: whoever panics may hold the one the vendors' clients share, and
/// a warning written from here could wait for the log.
pub fn report_panics(host: &str, key: &str, roots: Option<PathBuf>) {
    let posthog = PostHog::new(host, key, &Trust::new(roots));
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
        Fingerprint::panic(place),
        BACKEND,
        "panic",
        &cut(message, VALUE_MAX),
        &Detail {
            handled: false,
            lang: LANG_RUST,
            frames: &[("panic", place.to_owned())],
            properties: &[("location", told(place)), ("thread", told(thread))],
        },
        at,
    )
}

/// Marks a 5xx that `report_server_errors` already took, so an outer `.layer` and an inner `.route_layer`
/// of the same middleware do not double-report (MatchedPath is only set for `route_layer`).
#[derive(Clone, Copy)]
struct ServerErrorReported;

/// Why an answer is a 5xx, for `report_server_errors` to write in the log and to tell its kind by. Never in
/// an `$exception`.
#[derive(Clone)]
pub(crate) struct Said(pub(crate) String);

/// `response`, a 5xx, with the `error` it is for: what answers one itself, not as a `Failure`, answers through here.
pub(crate) fn because(error: &impl std::fmt::Display, response: impl IntoResponse) -> Response {
    let mut response = response.into_response();
    response.extensions_mut().insert(Said(error.to_string()));
    response
}

/// Which kind of failure an error is, by its words.
pub(crate) type TroubleOf = Arc<dyn Fn(&str) -> Trouble + Send + Sync>;

/// The kind of what an answer `said`, `other` where it said nothing.
fn cause(trouble: &TroubleOf, said: Option<&Said>) -> &'static str {
    let said = said.map_or("", |Said(said)| said);
    // The one lock whose waiting is told in the application's words.
    let trouble = if said == PlanError::Busy.to_string() { Trouble::LockNotHad } else { trouble(said) };
    trouble.as_str()
}

/// Wraps every route: an answer of 500 or more is one line in the log, with the route's pattern (never the path as
/// asked, which can carry names), the status and why, and an `$exception` labeled `source: weft-backend`, with the
/// request's id, the method, the route's pattern, the status and, where there is a database, the `cause`: which kind of
/// failure it was. Sent on the side.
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
    response.extensions_mut().insert(ServerErrorReported);
    // Contract template first, then Axum's matched template (internal `/v1/...` agent routes), then a coarse kind.
    let route = weft_contracts::operations::operation_for(&method, &path)
        .map(|op| op.path.to_owned())
        .or(matched)
        .unwrap_or_else(|| route_kind(&path).to_owned());
    let code = status.as_u16();
    let error = response.extensions().get::<Said>().map(|Said(said)| said.as_str());
    tracing::error!(route, status = code, error, "a request failed");
    let Some(analytics) = state.analytics.clone() else { return response };
    // Read first: whether every connection is in use is asked of the pool as it is now.
    let cause = state.database.trouble.as_ref().map(|trouble| cause(trouble, response.extensions().get()));
    let now = state.clock.now();
    if state.counted.quotas.take(&SERVER_ERRORS, &format!("{method} {route}"), now).is_err() {
        return response;
    }
    let kind = cause.map_or_else(String::new, |cause| format!(": {cause}"));
    let message = format!("{method} {route} answered {code}{kind}");
    let frame = format!("{method} {route}");
    let fingerprint = Fingerprint::answer(&method, &route, code, cause);
    let mut properties = vec![
        ("method", told(method)),
        ("route", told(route)),
        ("status", code.into()),
        ("handled_by", "http".into()),
    ];
    properties.extend(cause.map(|cause| ("cause", cause.into())));
    properties.extend(crate::requests::id().map(|id| ("request_id", told(id))));
    let event = exception(
        BACKEND,
        fingerprint,
        BACKEND,
        &format!("HTTP {code}"),
        &message,
        &Detail { handled: true, lang: LANG_RUST, frames: &[("route", frame)], properties: &properties },
        now,
    );
    crate::loops::aside(async move {
        if let Err(error) = analytics.capture_boxed(vec![event]).await {
            tracing::warn!(%error, "error tracking was not told of an error");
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
    /// An `ApiError`'s status, 0 when no answer came, and code; nothing of any other error.
    status: Option<u16>,
    #[serde(default)]
    code: String,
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
    seen: Extensions,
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
    let visitor = rate_key(state.visitors.address(&seen, &headers)).to_string();
    if state.counted.quotas.take(&BROWSER_ERRORS, &visitor, now).is_err() {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    if let Some(analytics) = state.analytics.clone() {
        let kind =
            if report.kind.trim().is_empty() { "Error".to_owned() } else { cut(&report.kind, TYPE_MAX) };
        let message = cut(&report.message, VALUE_MAX);
        let stack = cut(&report.stack, STACK_MAX);
        // The page's path alone: a query string can carry a token or an address.
        let page = cut(report.path.split(['?', '#']).next().unwrap_or_default(), PATH_MAX);
        let code = cut(&report.code, CODE_MAX);
        let ours = page_at(state.dashboard.as_deref(), &page).await;
        let refused = report.status.map(|status| (status, code.as_str()));
        let event = exception(
            FRONTEND,
            Fingerprint::browser(ours.as_deref(), &kind, &message, refused),
            FRONTEND,
            &kind,
            &message,
            &Detail {
                handled: false,
                lang: LANG_JAVASCRIPT,
                frames: &[("page", page.clone())],
                properties: &[("surface", "dashboard".into()), ("path", told(page)), ("stack", told(stack))],
            },
            now,
        );
        crate::loops::aside(async move {
            if let Err(error) = analytics.capture_boxed(vec![event]).await {
                tracing::warn!(%error, "error tracking was not told of an error");
            }
        });
    }
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
#[path = "errors_fingerprint_tests.rs"]
mod fingerprint_tests;
#[cfg(test)]
#[path = "errors_tests.rs"]
pub(crate) mod tests;
