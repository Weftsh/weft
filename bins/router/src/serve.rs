//! One request: which build, then the build's own routes (redirects, the filesystem, rewrites, headers),
//! then a file, or the app that serves the build.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use weft_contracts::{BYPASS_COOKIE, BYPASS_HEADER, HostRoute, RouteEnvironment, SET_BYPASS_COOKIE_HEADER};
use weft_domain::{RouteOutcome, RouteRequest};

use crate::files::{self, Site};
use crate::proxy::{self, plain as text};
use crate::state::RouterState;

pub(crate) async fn handle(State(state): State<Arc<RouterState>>, request: Request) -> Response {
    let (method, uri, headers) = (request.method().clone(), request.uri().clone(), request.headers().clone());
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(|h| h.split(':').next().unwrap_or(h).to_ascii_lowercase())
        .unwrap_or_default();
    let Some(route) = state.route_for(&host) else {
        return text(StatusCode::NOT_FOUND, &format!("No app is deployed at {host}."));
    };
    let keep_token = match open_preview(&state, &route, &headers) {
        Ok(keep) => keep,
        Err(refused) => return refused,
    };
    let compiled = match state.compiled(&route) {
        Ok(compiled) => compiled,
        Err(reason) => {
            return text(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("This build cannot be served: {reason}"),
            );
        }
    };
    let app = compiled.spec.web().is_some();
    if !app && method != Method::GET && method != Method::HEAD {
        return text(StatusCode::METHOD_NOT_ALLOWED, "static deployments answer GET and HEAD only");
    }
    let site = state.site(&route, &compiled.spec);
    let request_headers: Vec<(String, String)> = headers
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str().to_owned(), v.to_owned())))
        .collect();
    let cookies = parse_pairs(headers.get(header::COOKIE).and_then(|c| c.to_str().ok()).unwrap_or(""), ';');
    let query = parse_pairs(uri.query().unwrap_or(""), '&');
    let route_request = RouteRequest {
        path: uri.path(),
        host: &host,
        headers: &request_headers,
        cookies: &cookies,
        query: &query,
    };
    let resolution = compiled
        .table
        .resolve(&route_request, |path| site.as_ref().is_some_and(|site| site.resolve(path).is_some()));
    let target = Target { state: &state, route: &route, site: site.as_ref(), app, host: &host };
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
            let (path, rewritten_query) = match destination.split_once('?') {
                Some((path, query)) => (path, Some(query)),
                None => (destination.as_str(), None),
            };
            target.respond(path, rewritten_query.or(uri.query()), request).await
        }
        RouteOutcome::Serve => target.respond(uri.path(), uri.query(), request).await,
    };
    for (name, value) in resolution.headers {
        if let (Ok(name), Ok(value)) = (HeaderName::try_from(name), HeaderValue::try_from(value)) {
            response.headers_mut().insert(name, value);
        }
    }
    if let Some(token) = keep_token
        && let Ok(cookie) =
            HeaderValue::try_from(format!("{BYPASS_COOKIE}={token}; Path=/; HttpOnly; Secure; SameSite=Lax"))
    {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    if method == Method::HEAD {
        *response.body_mut() = Body::empty();
    }
    response
}

/// Zero trust: a preview is never served to someone the router has not identified. A bypass token (for CI,
/// Playwright, agents), sent in a header or kept in the cookie it set, is the one way in until GitHub
/// sign-in lands. `Ok` carries a token to keep in a cookie, when the request asked for one.
fn open_preview(
    state: &RouterState,
    route: &HostRoute,
    headers: &HeaderMap,
) -> Result<Option<String>, Response> {
    if route.environment != RouteEnvironment::Preview {
        return Ok(None);
    }
    let sent = headers.get(BYPASS_HEADER).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let cookie = parse_pairs(headers.get(header::COOKIE).and_then(|c| c.to_str().ok()).unwrap_or(""), ';')
        .into_iter()
        .find(|(name, _)| name == BYPASS_COOKIE)
        .map(|(_, value)| value);
    if !sent.clone().or(cookie).is_some_and(|token| state.bypass_allows(&route.project, &token)) {
        return Err(text(
            StatusCode::UNAUTHORIZED,
            &format!(
                "This preview needs GitHub sign-in, which this server does not offer yet. Automation can send a \
                 bypass token (`weft bypass create`) in the {BYPASS_HEADER} header."
            ),
        ));
    }
    let wants_cookie = headers.get(SET_BYPASS_COOKIE_HEADER).and_then(|v| v.to_str().ok()) == Some("true");
    Ok(sent.filter(|_| wants_cookie))
}

/// What answers a request once the routes have had their say.
struct Target<'a> {
    state: &'a RouterState,
    route: &'a HostRoute,
    /// The build's files; none for an app without an output directory, whose checkout is its source.
    site: Option<&'a Site>,
    app: bool,
    host: &'a str,
}

impl Target<'_> {
    /// A file if one is there (Vercel's filesystem phase), else the app, else the build's 404.
    async fn respond(&self, path: &str, query: Option<&str>, request: Request) -> Response {
        let readable = matches!(*request.method(), Method::GET | Method::HEAD);
        if let Some(found) = self.site.filter(|_| readable).and_then(|site| site.resolve(path))
            && let Ok(bytes) = tokio::fs::read(&found).await
        {
            return ([(header::CONTENT_TYPE, files::content_type(&found))], bytes).into_response();
        }
        if !self.app {
            return not_found(self.site).await;
        }
        let Some(upstream) = self.state.upstream_for(self.route) else {
            let mut starting =
                text(StatusCode::SERVICE_UNAVAILABLE, "This app is starting: try again in a moment.");
            starting.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("2"));
            return starting;
        };
        let visitor = request.extensions().get::<ConnectInfo<SocketAddr>>().map(|info| info.0);
        let path_and_query = query.map_or_else(|| path.to_owned(), |query| format!("{path}?{query}"));
        proxy::forward(&self.state.client, &upstream, &path_and_query, self.host, visitor, request).await
    }
}

/// The build's own `404.html` (with status 404), or a plain 404.
async fn not_found(site: Option<&Site>) -> Response {
    let page = match site {
        Some(site) => tokio::fs::read(site.root.join("404.html")).await.ok(),
        None => None,
    };
    match page {
        Some(page) => (StatusCode::NOT_FOUND, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], page)
            .into_response(),
        None => text(StatusCode::NOT_FOUND, "Not found."),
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

#[cfg(test)]
#[path = "serve_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "serve_app_tests.rs"]
mod app_tests;

#[cfg(test)]
#[path = "serve_bypass_tests.rs"]
mod bypass_tests;
