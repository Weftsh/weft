//! A request as it comes in, made to say one thing before anything reads it. A visitor writes the whole of a request,
//! and what two readers of it take differently is where one gets past the other: the router chose an app by the `Host`
//! up to its first `:` and handed the app the rest as it came, so `shop.com:x@evil.com` opened shop's app and named
//! another site in the links it writes. Here the host is read once, by one rule (`weft_domain::RequestHost`), and the
//! request goes on carrying what was read; a request that says no host, or two, is refused.

use axum::extract::Request;
use axum::http::uri::Scheme;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::Response;
use weft_domain::RequestHost;

use crate::proxy::plain as text;

/// The host `request` is for, its name in lower case, once the request says that alone: its `Host` is written as it
/// was read, and its request line names a path. Else why it is refused.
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
    request.headers_mut().insert(header::HOST, written);
    if request.uri().authority().is_some() {
        let path = request.uri().path_and_query().cloned().map(Uri::from);
        *request.uri_mut() = path.unwrap_or_default();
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

#[cfg(test)]
#[path = "entry_tests.rs"]
mod tests;
