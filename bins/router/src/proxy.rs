//! Forwarding a request to the app that serves it, on this server, and its answer back.

use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::Request;
use axum::http::header::{self, HeaderMap, HeaderName, HeaderValue};
use axum::http::{StatusCode, Uri, Version};
use axum::response::{IntoResponse, Response};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;

/// One connection pool for every app on the server.
pub(crate) type AppClient = Client<HttpConnector, Body>;

pub(crate) fn client() -> AppClient {
    Client::builder(TokioExecutor::new()).build_http()
}

/// Headers that describe one connection, not the request: never passed on (RFC 9110, section 7.6.1).
const HOP_BY_HOP: [&str; 8] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

/// Sends `request` to the app at `upstream` (`127.0.0.1:<port>`) for `path_and_query`, keeping the
/// visitor's `Host` and saying who asked, and whether over HTTPS, in the `X-Forwarded-*` headers.
pub(crate) async fn forward(
    client: &AppClient,
    upstream: &str,
    path_and_query: &str,
    (host, secure): (&str, bool),
    visitor: Option<SocketAddr>,
    request: Request,
) -> Response {
    let Ok(uri) = format!("http://{upstream}{path_and_query}").parse::<Uri>() else {
        return plain(StatusCode::BAD_REQUEST, "That path cannot be passed on.");
    };
    let (mut parts, body) = request.into_parts();
    // Apps are spoken to in HTTP/1.1, and visitors answered in their own version, whatever the app replies in.
    let visitor_version = parts.version;
    parts.version = Version::HTTP_11;
    parts.uri = uri;
    strip_hop_by_hop(&mut parts.headers);
    crate::preview::strip_credentials(&mut parts.headers);
    let forwarded = [
        ("x-forwarded-host", Some(host.to_owned())),
        ("x-forwarded-proto", Some(if secure { "https" } else { "http" }.to_owned())),
        ("x-forwarded-for", visitor.map(|address| address.ip().to_string())),
    ];
    for (name, value) in forwarded {
        if let Some(value) = value.and_then(|v| HeaderValue::from_str(&v).ok()) {
            parts.headers.insert(HeaderName::from_static(name), value);
        }
    }
    match client.request(Request::from_parts(parts, body)).await {
        Ok(answer) => {
            let (mut parts, body) = answer.into_parts();
            parts.version = visitor_version;
            strip_hop_by_hop(&mut parts.headers);
            Response::from_parts(parts, Body::new(body))
        }
        Err(_) => {
            plain(StatusCode::BAD_GATEWAY, "This app is not answering. It may be restarting: try again.")
        }
    }
}

/// Removes the hop-by-hop headers, and any the `Connection` header names.
fn strip_hop_by_hop(headers: &mut HeaderMap) {
    let named: Vec<String> = headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(',').map(|name| name.trim().to_ascii_lowercase()))
        .collect();
    for name in HOP_BY_HOP.iter().copied().map(str::to_owned).chain(named) {
        headers.remove(name.as_str());
    }
}

pub(crate) fn plain(status: StatusCode, message: &str) -> Response {
    (status, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], format!("{message}\n")).into_response()
}
