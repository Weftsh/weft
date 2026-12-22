//! A request as it comes in, made to say one thing before anything reads it. A visitor writes the whole of a request,
//! and what two readers of it take differently is where one gets past the other: the router chose an app by the `Host`
//! up to its first `:` and handed the app the rest as it came, so `shop.com:x@evil.com` opened shop's app and named
//! another site in the links it writes. Here the host is read once, by one rule (`weft_domain::RequestHost`), and the
//! request goes on carrying what was read; a request that says no host, or two, is refused.
//!
//! What belongs to the visitor's connection rather than the request (RFC 9110, section 7.6.1) is taken off here too,
//! before the router adds a word of its own: a `Connection` header names headers to take off, and one read later took
//! off what the router had said, such as which function to run. The one thing kept of it is a WebSocket's request.

use axum::extract::Request;
use axum::http::header::{self, HeaderMap, HeaderValue};
use axum::http::uri::{PathAndQuery, Scheme};
use axum::http::{Method, StatusCode, Uri};
use axum::response::Response;
use weft_domain::{CanonicalPath, RequestHost};

use crate::names;
use crate::proxy::plain as text;

/// The one protocol a connection is ever switched to.
pub(crate) const WEBSOCKET: &str = "websocket";

/// Marks a visitor's request to switch to a WebSocket. Any other switch (HTTP/2 in the clear, say) would open a tunnel
/// in which requests reach the app past everything the router does with one: its project's rate limit and access log,
/// its build's routes, and every header the router takes off or says itself. It is answered as if not asked for, as
/// RFC 9110 lets any server do (section 7.8).
#[derive(Debug, Clone, Copy)]
pub(crate) struct WebSocket;

/// The host `request` is for, its name in lower case, once the request says that alone: its `Host` is written as it
/// was read, its request line names a path that steps nowhere, and nothing of its connection's is left on it. Else why
/// it is refused.
pub(crate) fn enter(request: &mut Request) -> Result<String, Response> {
    if request.method() == Method::CONNECT {
        return Err(text(StatusCode::METHOD_NOT_ALLOWED, "This server is no proxy: it takes no CONNECT."));
    }
    let Some((host, written)) = said(request).and_then(|host| {
        let written = HeaderValue::try_from(host.to_string()).ok()?;
        Some((host, written))
    }) else {
        return Err(text(
            StatusCode::BAD_REQUEST,
            "This request must name one host, as its Host header does.",
        ));
    };
    if request.uri().authority().is_some() {
        let path = request.uri().path_and_query().cloned().map(Uri::from);
        *request.uri_mut() = path.unwrap_or_default();
    }
    if let Some(path) = CanonicalPath::stepped(request.uri().path()) {
        let query = request.uri().query().map(|query| format!("?{query}")).unwrap_or_default();
        let Ok(path) = PathAndQuery::try_from(path + &query) else {
            return Err(text(StatusCode::BAD_REQUEST, "This request's path cannot be read."));
        };
        *request.uri_mut() = Uri::from(path);
    }
    let websocket = request.method() == Method::GET && asks_for_a_websocket(request.headers());
    // A name the router reads or says is never one of the connection's: what a proxy it trusts says of the visitor
    // stays said, whatever the visitor's `Connection` names.
    off_the_connection(request.headers_mut(), |name| names::whose(name).is_some());
    request.headers_mut().insert(header::HOST, written);
    if websocket {
        // Without its `Connection`, for the build's routes to read, and marked, for `proxy` to ask the app.
        request.headers_mut().insert(header::UPGRADE, HeaderValue::from_static(WEBSOCKET));
        request.extensions_mut().insert(WebSocket);
    }
    Ok(host.name().to_owned())
}

/// The host a request that has come in asks for, or none where it names none, or two.
pub(crate) fn asked_host(headers: &HeaderMap) -> Option<RequestHost> {
    let mut hosts = headers.get_all(header::HOST).iter();
    let (host, None) = (hosts.next()?, hosts.next()) else { return None };
    RequestHost::parse(host.to_str().ok()?)
}

/// The host its `Host` header and its request line agree on: either may say it alone (HTTP/2's requests name it in the
/// line, HTTP/1.1's in the header), and one that says both must say the same.
fn said(request: &Request) -> Option<RequestHost> {
    let line = match request.uri().authority() {
        Some(authority) => Some(RequestHost::parse(authority.as_str())?),
        None => None,
    };
    if line.is_some() && !request.headers().contains_key(header::HOST) {
        return line;
    }
    let host = asked_host(request.headers())?;
    let usual = if request.uri().scheme() == Some(&Scheme::HTTPS) { 443 } else { 80 };
    let port = |host: &RequestHost| host.port().unwrap_or(usual);
    let agreed = line.is_none_or(|line| line.name() == host.name() && port(&line) == port(&host));
    agreed.then_some(host)
}

/// Whether a request with `headers` asks to switch to a WebSocket and to nothing else.
fn asks_for_a_websocket(headers: &HeaderMap) -> bool {
    names_a_websocket(headers) && tokens(headers).any(|token| token.eq_ignore_ascii_case("upgrade"))
}

/// Whether the protocol `headers`, a request's or its answer's, name to switch to is a WebSocket and nothing else.
pub(crate) fn names_a_websocket(headers: &HeaderMap) -> bool {
    let mut named = headers.get_all(header::UPGRADE).iter();
    let (Some(protocol), None) = (named.next(), named.next()) else { return false };
    protocol.as_bytes().trim_ascii().eq_ignore_ascii_case(WEBSOCKET.as_bytes())
}

/// Headers that describe one connection, not the request: never passed on (RFC 9110, section 7.6.1), with the one an
/// older proxy sends in their place and the settings of the switch to HTTP/2 the router never makes.
const HOP_BY_HOP: [&str; 10] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "proxy-connection",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "http2-settings",
];

/// Takes off the hop-by-hop headers, and any the `Connection` header names but those `kept` keeps.
pub(crate) fn off_the_connection(headers: &mut HeaderMap, kept: impl Fn(&str) -> bool) {
    let named: Vec<String> =
        tokens(headers).map(str::to_ascii_lowercase).filter(|name| !kept(name)).collect();
    for name in HOP_BY_HOP.into_iter().chain(named.iter().map(String::as_str)) {
        headers.remove(name);
    }
}

/// What the `Connection` header lists.
fn tokens(headers: &HeaderMap) -> impl Iterator<Item = &str> {
    let values = headers.get_all(header::CONNECTION).iter().filter_map(|value| value.to_str().ok());
    values.flat_map(|value| value.split(',')).map(str::trim)
}

#[cfg(test)]
#[path = "entry_tests.rs"]
mod tests;
