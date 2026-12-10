//! Weft's own cookies at the router (decision 0173): each kept to the host that set it by a `__Host-` name over HTTPS,
//! so no app, preview or other host under the same domain can set one a router then reads.

use axum::http::{HeaderMap, header};
use weft_domain::{HOST_PREFIX, own_cookie};

use crate::state::RouterState;

/// Weft's cookie `name` as this router's visitors keep it: `__Host-<name>` over HTTPS, which no other host can set
/// or replace, and the name alone over plain HTTP (decision 0173). Only that name is read.
pub(crate) fn own(state: &RouterState, name: &str) -> String {
    own_cookie(name, state.scheme == "https")
}

/// Whether a cookie called `name` is Weft's `ours`, by either name: neither reaches an app.
pub(crate) fn either(name: &str, ours: &str) -> bool {
    name.strip_prefix(HOST_PREFIX).unwrap_or(name) == ours
}

/// The cookies a request carries, by name.
pub(crate) fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(name)?.strip_prefix('='))
}

#[cfg(test)]
#[path = "cookies_tests.rs"]
mod tests;
