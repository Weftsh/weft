//! What a visitor sees while a frozen app wakes (decision 0017), moves between servers (decision 0071) or is started
//! again on its server (decision 0034): after two seconds a browser gets a page that says so and reloads itself;
//! anything else waits up to the hard limit, then gets a retryable 503.

use std::time::Duration;

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use weft_contracts::FROZEN_HEADER;

use crate::proxy::plain;

/// How long a browser waits on a waking app before it is shown the waking page.
pub(crate) const PAGE_AFTER: Duration = Duration::from_secs(2);
/// How long anything else waits before it is told to try again.
pub(crate) const HARD_LIMIT: Duration = Duration::from_secs(30);

fn escape(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '<' => "&lt;".to_owned(),
            '>' => "&gt;".to_owned(),
            '&' => "&amp;".to_owned(),
            '"' => "&quot;".to_owned(),
            other => other.to_string(),
        })
        .collect()
}

fn retry_after(mut response: Response, seconds: &'static str) -> Response {
    response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static(seconds));
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// The page a browser sees while the app starts: it reloads itself every two seconds.
pub(crate) fn page(host: &str) -> Response {
    let said = "This preview was asleep to free its server's memory. It is starting now; this page reloads by itself.";
    reloading(&format!("Waking {host}"), said)
}

/// The page a browser sees while the app moves to another server (decision 0071): it reloads itself too.
pub(crate) fn moving_page(host: &str) -> Response {
    let said =
        "This app is moving to another server, and starts there in a moment; this page reloads by itself.";
    reloading(&format!("Moving {host}"), said)
}

/// The page a browser sees while its server starts the app again (after the server or its agent restarted): it
/// reloads itself too.
pub(crate) fn starting_page(host: &str) -> Response {
    reloading(&format!("Starting {host}"), "This app is starting on its server; this page reloads by itself.")
}

/// For a program that waited the whole hard limit on an app its server is starting.
pub(crate) fn still_starting() -> Response {
    retry_after(plain(StatusCode::SERVICE_UNAVAILABLE, "This app is starting: try again in a moment."), "2")
}

/// For a program that waited the whole hard limit on an app moving between servers.
pub(crate) fn still_moving() -> Response {
    let message =
        "This app is moving to another server and is not answering there yet: try again in a moment.";
    retry_after(plain(StatusCode::SERVICE_UNAVAILABLE, message), "2")
}

/// The waking page's style: the one thing inline its policy lets it apply.
const STYLE: &str = ":root{color-scheme:light dark;--bg:#f6f7f9;--fg:#14161c;--muted:#5b6170;--accent:#4f5bd5}\
     @media (prefers-color-scheme:dark){:root{--bg:#0d0f14;--fg:#e8eaf0;--muted:#a3a9b8;--accent:#8c97ff}}\
     body{margin:0;min-height:100vh;display:grid;place-items:center;background:var(--bg);color:var(--fg);\
     font:16px/1.5 system-ui,-apple-system,sans-serif}main{max-width:32rem;padding:2rem 1rem;text-align:center}\
     h1{font-size:1.4rem;margin:.75rem 0;overflow-wrap:anywhere}p{color:var(--muted);margin:.5rem 0}\
     .dot{display:inline-block;width:.7rem;height:.7rem;border-radius:50%;background:var(--accent);\
     animation:pulse 1s ease-in-out infinite}@keyframes pulse{50%{opacity:.3}}\
     @media (prefers-reduced-motion:reduce){.dot{animation:none}}";

/// A page titled `title`, saying `said`, that reloads itself every two seconds. It is Weft's, not the app's, so it
/// runs nothing, applies only its own style and is never framed (decision 0120).
fn reloading(title: &str, said: &str) -> Response {
    let (title, said) = (escape(title), escape(said));
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <meta http-equiv=\"refresh\" content=\"2\"><title>{title}</title><style>{STYLE}</style></head><body><main>\
         <span class=\"dot\" aria-hidden=\"true\"></span><h1>{title}</h1>\
         <p>{said}</p><p><small>Weft</small></p></main></body></html>"
    );
    let policy = format!(
        "default-src 'none'; style-src '{}'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        weft_adapter_crypto::csp_hash(STYLE)
    );
    let mut response =
        (StatusCode::SERVICE_UNAVAILABLE, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], html)
            .into_response();
    if let Ok(policy) = HeaderValue::from_str(&policy) {
        response.headers_mut().insert(header::CONTENT_SECURITY_POLICY, policy);
    }
    response.headers_mut().insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    retry_after(response, "2")
}

/// For a program that waited the whole hard limit.
pub(crate) fn still_waking() -> Response {
    let message = format!(
        "This app was asleep and is still starting after {} seconds: try again in a moment.",
        HARD_LIMIT.as_secs()
    );
    retry_after(plain(StatusCode::SERVICE_UNAVAILABLE, &message), "5")
}

/// When the agent could not start it. The reason stays in the project's logs, not on a visitor's screen.
pub(crate) fn could_not_start() -> Response {
    let message =
        "This app was asleep and could not be started. Its project's logs say why; try again later.";
    retry_after(plain(StatusCode::SERVICE_UNAVAILABLE, message), "30")
}

/// An app its server stopped for filling the disk (decision 0185): nothing wakes it until its project deploys again,
/// so there is no time to come back after, and the project's logs say why.
pub(crate) fn filled_disk() -> Response {
    let message = "This app was stopped: it was filling its server's disk.";
    let mut response = plain(StatusCode::SERVICE_UNAVAILABLE, message);
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// An uptime check of an app that is asleep (decision 0055): answered here, as up, so the check never wakes it.
pub(crate) fn asleep() -> Response {
    let mut response = plain(StatusCode::OK, "This app is asleep; a visitor's request wakes it.");
    response.headers_mut().insert(FROZEN_HEADER, HeaderValue::from_static("1"));
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
