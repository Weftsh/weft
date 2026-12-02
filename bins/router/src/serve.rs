//! One request: which build, then the build's own routes (redirects, the filesystem, rewrites, headers),
//! then the file.

use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use weft_contracts::RouteEnvironment;
use weft_domain::{RouteOutcome, RouteRequest};

use crate::files;
use crate::state::RouterState;

pub(crate) async fn handle(
    State(state): State<Arc<RouterState>>,
    method: Method,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return text(StatusCode::METHOD_NOT_ALLOWED, "static deployments answer GET and HEAD only");
    }
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(|h| h.split(':').next().unwrap_or(h).to_ascii_lowercase())
        .unwrap_or_default();
    let Some(route) = state.route_for(&host) else {
        return text(StatusCode::NOT_FOUND, &format!("No app is deployed at {host}."));
    };
    if route.environment == RouteEnvironment::Preview {
        // Zero trust: a preview is never served to someone the router has not identified.
        return text(
            StatusCode::UNAUTHORIZED,
            "This preview needs GitHub sign-in, which this server does not offer yet.",
        );
    }
    let compiled = match state.compiled(&route) {
        Ok(compiled) => compiled,
        Err(reason) => {
            return text(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("This build cannot be served: {reason}"),
            );
        }
    };
    let root = state.served_root(&route, &compiled.spec);
    let clean = compiled.spec.url_style.clean_urls;
    let request_headers: Vec<(String, String)> = headers
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str().to_owned(), v.to_owned())))
        .collect();
    let cookies = parse_pairs(headers.get(header::COOKIE).and_then(|c| c.to_str().ok()).unwrap_or(""), ';');
    let query = parse_pairs(uri.query().unwrap_or(""), '&');
    let request = RouteRequest {
        path: uri.path(),
        host: &host,
        headers: &request_headers,
        cookies: &cookies,
        query: &query,
    };
    let resolution = compiled.table.resolve(&request, |path| files::resolve(&root, path, clean).is_some());
    let mut response = match resolution.outcome {
        RouteOutcome::Redirect { location, status } => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::PERMANENT_REDIRECT);
            (status, [(header::LOCATION, location)]).into_response()
        }
        RouteOutcome::Rewrite { destination }
            if destination.starts_with("http://") || destination.starts_with("https://") =>
        {
            text(StatusCode::BAD_GATEWAY, "Rewrites to other hosts are not supported on Weft yet.")
        }
        RouteOutcome::Rewrite { destination } => {
            file(&root, destination.split('?').next().unwrap_or("/"), clean).await
        }
        RouteOutcome::Serve => file(&root, uri.path(), clean).await,
    };
    for (name, value) in resolution.headers {
        if let (Ok(name), Ok(value)) = (HeaderName::try_from(name), HeaderValue::try_from(value)) {
            response.headers_mut().insert(name, value);
        }
    }
    if method == Method::HEAD {
        *response.body_mut() = Body::empty();
    }
    response
}

/// The file at `path`, or the build's own `404.html` (with status 404), or a plain 404.
async fn file(root: &Path, path: &str, clean: bool) -> Response {
    if let Some(found) = files::resolve(root, path, clean)
        && let Ok(bytes) = tokio::fs::read(&found).await
    {
        return ([(header::CONTENT_TYPE, files::content_type(&found))], bytes).into_response();
    }
    match tokio::fs::read(root.join("404.html")).await {
        Ok(page) => (StatusCode::NOT_FOUND, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], page)
            .into_response(),
        Err(_) => text(StatusCode::NOT_FOUND, "Not found."),
    }
}

fn parse_pairs(text: &str, separator: char) -> Vec<(String, String)> {
    text.split(separator)
        .filter_map(|pair| {
            let pair = pair.trim();
            (!pair.is_empty()).then(|| match pair.split_once('=') {
                Some((k, v)) => (k.to_owned(), v.to_owned()),
                None => (pair.to_owned(), String::new()),
            })
        })
        .collect()
}

fn text(status: StatusCode, message: &str) -> Response {
    (status, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], format!("{message}\n")).into_response()
}

#[cfg(test)]
#[path = "serve_tests.rs"]
mod tests;
