//! Weft's own cookies at the router (decision 0173): each kept to the host that set it by a `__Host-` name over HTTPS,
//! so no app, preview or other host under the same domain can set one a router then reads.

use axum::http::{HeaderMap, HeaderValue, header};
use weft_contracts::{BYPASS_COOKIE, PENDING_COOKIE, PREVIEW_COOKIE, SHARE_COOKIE, SMOKE_COOKIE};
use weft_domain::{HOST_PREFIX, own_cookie};

use crate::state::RouterState;

/// Weft's cookie `name` as this router's visitors keep it: `__Host-<name>` over HTTPS, which no other host can set
/// or replace, and the name alone over plain HTTP (decision 0173). Only that name is read.
pub(crate) fn own(state: &RouterState, name: &str) -> String {
    own_cookie(name, state.scheme == "https")
}

/// The cookie a service's door leaves in a browser it let in (`service_door`): what `Authorization: Basic` says.
pub(crate) const SERVICE_COOKIE: &str = "weft_service";

/// Every cookie that is Weft's, by the name it has over plain HTTP: what opens a preview or a service, and what a sign-in
/// and a smoke test keep on the way. No build's routes, app or service is sent one, by either name.
const OURS: [&str; 6] =
    [PREVIEW_COOKIE, PENDING_COOKIE, BYPASS_COOKIE, SHARE_COOKIE, SMOKE_COOKIE, SERVICE_COOKIE];

/// The cookies a request carries, each a name and a value as the browser wrote them, in bytes: a browser sends a
/// cookie's non-ASCII value as it was set, and reading the header as text would drop every cookie beside it.
fn pairs(headers: &HeaderMap) -> impl Iterator<Item = &[u8]> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .flat_map(|value| value.as_bytes().split(|byte| *byte == b';'))
        .map(<[u8]>::trim_ascii)
        .filter(|pair| !pair.is_empty())
}

/// A cookie's name and its value, empty for one written without `=`.
fn split(pair: &[u8]) -> (&[u8], &[u8]) {
    let at = pair.iter().position(|byte| *byte == b'=').unwrap_or(pair.len());
    let (name, value) = pair.split_at_checked(at).unwrap_or((pair, b""));
    (name, value.strip_prefix(b"=").unwrap_or(value))
}

/// The value of the cookie `name`, one of Weft's or a build's own secrets, which are plain text.
pub(crate) fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let (_, value) = pairs(headers).map(split).find(|(named, _)| *named == name.as_bytes())?;
    std::str::from_utf8(value).ok()
}

/// Every cookie of the request's as text, for the conditions of a build's routes to read: what is not UTF-8 in one is
/// replaced there, and takes no other with it.
pub(crate) fn readable(headers: &HeaderMap) -> Vec<(String, String)> {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    pairs(headers).map(split).map(|(name, value)| (text(name), text(value))).collect()
}

/// Takes every cookie of Weft's off the request, by either name, and leaves the rest byte for byte.
pub(crate) fn take_ours(headers: &mut HeaderMap) {
    take(headers, &OURS);
}

/// Takes the cookies named `names` off the request, with or without the prefix, and leaves the rest byte for byte.
pub(crate) fn take(headers: &mut HeaderMap, names: &[&str]) {
    let taken = |pair: &[u8]| {
        let (name, _) = split(pair);
        let name = name.strip_prefix(HOST_PREFIX.as_bytes()).unwrap_or(name);
        names.iter().any(|ours| ours.as_bytes() == name)
    };
    if !pairs(headers).any(taken) {
        return;
    }
    let kept: Vec<&[u8]> = pairs(headers).filter(|pair| !taken(pair)).collect();
    let kept = kept.join(b"; ".as_slice());
    headers.remove(header::COOKIE);
    if let Some(kept) = HeaderValue::from_bytes(&kept).ok().filter(|kept| !kept.is_empty()) {
        headers.insert(header::COOKIE, kept);
    }
}

#[cfg(test)]
#[path = "cookies_tests.rs"]
mod tests;
