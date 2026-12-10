//! The server's own smoke test of a preview (decision 0084), past its sign-in. The agent's headless browser cannot
//! send the server's own key in a header, so it brings a grant: an HMAC of the host and a time two minutes on, under
//! a key derived from the server's own. From this server alone, a grant in the query is kept in a cookie by a
//! redirect to the same address without it, and the page's requests that carry the cookie are the server's own. The
//! cookie never reaches an app, whoever sends it.

use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use weft_adapter_crypto::HmacSha256;
use weft_contracts::{
    LOCAL_KEY_FILE, SMOKE_COOKIE, SMOKE_GRANT_PARAM, SMOKE_GRANT_PURPOSE, SMOKE_GRANT_SECONDS,
    smoke_grant_holds,
};
use weft_ports::MessageAuth;

use crate::cookies::{either, own};
use crate::state::RouterState;

/// What a request's smoke grant makes of it.
pub(crate) enum Smoke {
    /// A grant in the query: the redirect that keeps it in a cookie.
    Keep(Response),
    /// The server's own smoke test, by the grant in its cookie.
    Ours,
    /// No grant this router takes.
    Not,
}

/// Takes the grant's cookie off the request, so no app sees it; then what its grant, if any, makes of it.
pub(crate) fn admit(state: &RouterState, host: &str, from_this_server: bool, request: &mut Request) -> Smoke {
    let kept = take_cookie(state, request);
    if !from_this_server {
        return Smoke::Not;
    }
    let good = |grant: &String| holds(state, host, grant);
    if let Some(grant) = asked(request).filter(good) {
        return Smoke::Keep(keep(state, request, &grant));
    }
    if kept.as_ref().is_some_and(good) { Smoke::Ours } else { Smoke::Not }
}

fn holds(state: &RouterState, host: &str, grant: &str) -> bool {
    let Ok(key) = std::fs::read_to_string(state.data_dir().join(LOCAL_KEY_FILE)) else { return false };
    let key = key.trim();
    let now = state.clock.now().as_millis() / 1_000;
    !key.is_empty()
        && smoke_grant_holds(grant, host, now, |message, tag| {
            HmacSha256::derived_from(key, SMOKE_GRANT_PURPOSE).verify(message, tag)
        })
}

/// The grant the query carries.
fn asked(request: &Request) -> Option<String> {
    let query = request.uri().query()?;
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix(SMOKE_GRANT_PARAM)?.strip_prefix('='))
        .map(str::to_owned)
}

/// To the same address without the grant, keeping it in a cookie only scripts cannot read.
fn keep(state: &RouterState, request: &Request, grant: &str) -> Response {
    let uri = request.uri();
    let rest: Vec<&str> = uri
        .query()
        .unwrap_or("")
        .split('&')
        .filter(|pair| !pair.is_empty() && pair.split('=').next() != Some(SMOKE_GRANT_PARAM))
        .collect();
    let to =
        if rest.is_empty() { uri.path().to_owned() } else { format!("{}?{}", uri.path(), rest.join("&")) };
    let secure = if state.scheme == "https" { "; Secure" } else { "" };
    let cookie = format!(
        "{}={grant}; Path=/; Max-Age={SMOKE_GRANT_SECONDS}; HttpOnly; SameSite=Lax{secure}",
        own(state, SMOKE_COOKIE)
    );
    let mut response = (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response();
    if let Ok(cookie) = HeaderValue::try_from(cookie) {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
}

/// Whether the request brings a grant this router takes for `host`, in its query or its cookie (whoever sent it:
/// the caller asks only of a request from this server).
pub(crate) fn brought(state: &RouterState, host: &str, request: &Request) -> bool {
    let good = |grant: String| holds(state, host, &grant);
    asked(request).is_some_and(good) || cookies(state, request).kept.is_some_and(good)
}

/// The request's cookies, sorted: the grant's, if it sends one by the name this router gives it (decision 0173);
/// the others; and whether it sent the grant's cookie by either name.
struct Sorted {
    kept: Option<String>,
    others: Vec<String>,
    sent: bool,
}

fn cookies(state: &RouterState, request: &Request) -> Sorted {
    let ours = own(state, SMOKE_COOKIE);
    let mut sorted = Sorted { kept: None, others: Vec::new(), sent: false };
    for value in request.headers().get_all(header::COOKIE) {
        for pair in value.to_str().unwrap_or("").split(';').map(str::trim).filter(|pair| !pair.is_empty()) {
            let (name, grant) = pair.split_once('=').unwrap_or((pair, ""));
            if either(name, SMOKE_COOKIE) {
                sorted.sent = true;
                sorted.kept = (name == ours).then(|| grant.to_owned()).or(sorted.kept);
            } else {
                sorted.others.push(pair.to_owned());
            }
        }
    }
    sorted
}

/// Takes the grant's cookie, by either name, out of the request's cookies, and returns it.
fn take_cookie(state: &RouterState, request: &mut Request) -> Option<String> {
    let Sorted { kept, others, sent } = cookies(state, request);
    if sent {
        request.headers_mut().remove(header::COOKIE);
        let rest = Some(others.join("; ")).filter(|rest| !rest.is_empty());
        if let Some(value) = rest.and_then(|rest| HeaderValue::try_from(rest).ok()) {
            request.headers_mut().insert(header::COOKIE, value);
        }
    }
    kept
}
