//! One request: which build, then the build's own routes (redirects, the filesystem, rewrites, headers),
//! then a file, or the app that serves the build. A build that left `.vercel/output` is routed by its own
//! `config.json` instead (`output`).

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use weft_contracts::{HostRoute, RouteMove, Upstreams};
use weft_domain::{RouteOutcome, RouteRequest};

use crate::challenges::First;
use crate::files::{self, Site};
use crate::firewall::{self, Visitor};
use crate::https::Secure;
use crate::identity;
use crate::images;
use crate::lifecycle::{Admission, CheckAdmission};
use crate::load::Matched;
use crate::meter::ForApp;
use crate::moving;
use crate::output;
use crate::preview;
use crate::proxy::{self, Via, plain as text};
use crate::state::{Compiled, RouterState};
use crate::waking;

pub(crate) async fn handle(State(state): State<Arc<RouterState>>, request: Request) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(|h| h.split(':').next().unwrap_or(h).to_ascii_lowercase())
        .unwrap_or_default();
    // An edge server sends on a request for an app on another of the team's servers, challenges and all (decision 0086).
    if let Some(to) = crate::edge::to_pass(&state, &host, &request) {
        return crate::edge::send_on(&state, to, &host, request).await;
    }
    let mut request = match crate::challenges::first(&state, request, &host).await {
        First::Answered(answered) => return answered,
        First::Carry(request) => request,
    };
    firewall::note_visitor(&mut request, &state.trusted());
    let Some((route, matched, guard)) = state.match_route(&host) else {
        return text(StatusCode::NOT_FOUND, &format!("No app is deployed at {host}."));
    };
    let app = Upstreams::key(&route.project, &route.revision);
    // The project's firewall first (decision 0056): before sign-in, the build's routes or a wake, or a move's hold.
    let screened = firewall::screen(&state, &host, (&route.project, guard.as_deref()), &mut request);
    let screenshot = weft_domain::ScreenshotToken::of_path(request.uri().path());
    let whole_log = request.uri().path() == weft_contracts::WHOLE_LOG_PATH;
    let full_metrics = request.uri().path() == weft_contracts::METRICS_PATH;
    let (mut response, ours) = match screened {
        Some(refused) => (refused, true),
        None => match matched {
            // The project's whole log, to a grant for this host (decision 0085): not a request of the app's.
            Some(_) if whole_log => {
                let (method, uri) = (request.method(), request.uri());
                (crate::whole_log::answer(&state, &host, &route.project, method, uri), false)
            }
            // Its full metrics, to a grant for this host (decision 0099): not a request of the app's either.
            Some(_) if full_metrics => {
                let (method, uri) = (request.method(), request.uri());
                (crate::full_metrics::answer(&state, &host, &route.project, method, uri).await, false)
            }
            // A preview's screenshot is for anyone its firewall lets in, signed in or not (decision 0084).
            Some(_) if let Some(token) = screenshot => {
                (crate::screenshots::answer(&state, &route, &token, request.method()).await, true)
            }
            Some(matched) => (for_route(&state, &host, route, matched, request).await, true),
            // Moving through this server (decision 0071): what it sends on is counted where it is answered.
            None => moving::answer(&state, &host, route, request).await,
        },
    };
    if ours {
        response.extensions_mut().insert(ForApp(app));
    }
    response
}

/// The answer for a request whose host is `route`'s.
pub(crate) async fn for_route(
    state: &Arc<RouterState>,
    host: &str,
    route: HostRoute,
    matched: Matched,
    mut request: Request,
) -> Response {
    let (method, uri) = (request.method().clone(), request.uri().clone());
    let address = request.extensions().get::<Visitor>().map(|visitor| visitor.0);
    let this_server = request.extensions().get::<firewall::ThisServer>().is_some();
    let asked = preview::Asked { method: &method, uri: &uri, headers: request.headers(), this_server };
    let passed = match preview::gate(state, &route, &asked, address) {
        Ok(passed) => passed,
        Err(answered) => return answered,
    };
    // Before the build's middleware, routes or app see it: the identity the app reads is the server's or none.
    identity::tell_app(state, host, passed.person.as_deref(), request.headers_mut());
    let compiled = match state.compiled(&route) {
        Ok(compiled) => compiled,
        // The reason (a path on this server) is for the operator's log, never for a visitor.
        Err(reason) => {
            eprintln!("{host}: this build cannot be served: {reason}");
            return text(
                StatusCode::SERVICE_UNAVAILABLE,
                "This app is not ready on this server yet. Try again in a moment.",
            );
        }
    };
    let app = compiled.spec.web().is_some();
    if !app && method != Method::GET && method != Method::HEAD {
        return text(StatusCode::METHOD_NOT_ALLOWED, "static deployments answer GET and HEAD only");
    }
    let site = state.site(&route, &compiled.spec);
    if let Some(settings) = compiled.spec.images.as_ref().filter(|_| uri.path() == images::IMAGE_PATH) {
        return images::answer(state, &route, settings, site.as_ref(), &uri, request.headers()).await;
    }
    let secure = request.extensions().get::<Secure>().is_some();
    let target = Target { state, route: &route, matched: &matched, site: site.as_ref(), app, host, secure };
    let (mut response, headers) = match &compiled.output {
        Some(routes) => output::answer(&target, routes, request).await,
        None => routed(&target, &compiled, request).await,
    };
    finish(&mut response, headers, passed.cookies);
    if method == Method::HEAD {
        *response.body_mut() = Body::empty();
    }
    response
}

/// A build routed by its `vercel.json`: the response, and the headers its rules add.
async fn routed(
    target: &Target<'_>,
    compiled: &Compiled,
    request: Request,
) -> (Response, Vec<(String, String)>) {
    let (uri, headers) = (request.uri().clone(), request.headers().clone());
    let request_headers: Vec<(String, String)> = headers
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str().to_owned(), v.to_owned())))
        .collect();
    let cookies = parse_pairs(headers.get(header::COOKIE).and_then(|c| c.to_str().ok()).unwrap_or(""), ';');
    let query = parse_pairs(uri.query().unwrap_or(""), '&');
    let route_request = RouteRequest {
        path: uri.path(),
        host: target.host,
        headers: &request_headers,
        cookies: &cookies,
        query: &query,
    };
    let site = target.site;
    let resolution =
        compiled.table.resolve(&route_request, |path| site.is_some_and(|site| site.resolve(path).is_some()));
    let response = match resolution.outcome {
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
    (response, resolution.headers)
}

/// The deploy's headers for this path, and the cookies the router sets, on whatever answered.
fn finish(response: &mut Response, headers: Vec<(String, String)>, set_cookies: Vec<String>) {
    for (name, value) in headers {
        match (HeaderName::try_from(name), HeaderValue::try_from(value)) {
            // Each cookie a build's middleware sets is kept; any other header a route gives replaces the answer's.
            (Ok(name), Ok(value)) if name == header::SET_COOKIE => {
                response.headers_mut().append(name, value);
            }
            (Ok(name), Ok(value)) => {
                response.headers_mut().insert(name, value);
            }
            _ => {}
        }
    }
    for cookie in set_cookies {
        if let Ok(cookie) = HeaderValue::try_from(cookie) {
            response.headers_mut().append(header::SET_COOKIE, cookie);
        }
    }
}

/// What answers a request once the routes have had their say.
pub(crate) struct Target<'a> {
    pub(crate) state: &'a RouterState,
    route: &'a HostRoute,
    /// The request, counted as matched to the route's app until it is sent to a replica.
    matched: &'a Matched,
    /// The build's files; none for an app without an output directory, whose checkout is its source.
    pub(crate) site: Option<&'a Site>,
    pub(crate) app: bool,
    pub(crate) host: &'a str,
    /// Whether the visitor came over HTTPS.
    secure: bool,
}

impl Target<'_> {
    /// A file if one is there (Vercel's filesystem phase), else the app, else the build's 404.
    async fn respond(&self, path: &str, query: Option<&str>, request: Request) -> Response {
        let readable = matches!(*request.method(), Method::GET | Method::HEAD);
        if let Some(site) = self.site.filter(|_| readable)
            && let Some(found) = site.resolve(path)
            && let Some(sent) = self
                .state
                .gzipped
                .file(&site.root, &found, files::content_type(&found), request.headers())
                .await
        {
            return sent;
        }
        if !self.app {
            return not_found(self.site).await;
        }
        self.to_app(path, query, request).await
    }

    /// The app, with `path` and `query`.
    pub(crate) async fn to_app(&self, path: &str, query: Option<&str>, request: Request) -> Response {
        // A frozen app is woken first; the guard keeps it from being frozen until its answer has gone back.
        let in_flight = match &self.state.lifecycle {
            None => None,
            // An uptime check never wakes an app, nor keeps one from freezing (decision 0055).
            Some(lifecycle) if is_uptime_check(&request) => {
                let key = Upstreams::key(&self.route.project, &self.route.revision);
                match lifecycle.admit_check(&key, &self.state.clock, self.state.wake_waits.1).await {
                    CheckAdmission::Go(guard) => Some(guard),
                    CheckAdmission::Asleep => return waking::asleep(),
                    CheckAdmission::NotReady => return waking::still_waking(),
                }
            }
            Some(lifecycle) => {
                let browser = wants_a_page(&request);
                let (page_after, hard_limit) = self.state.wake_waits;
                let wait = if browser { page_after } else { hard_limit };
                let key = Upstreams::key(&self.route.project, &self.route.revision);
                match lifecycle.admit(&key, &self.state.clock, wait).await {
                    Admission::Go(guard) => Some(guard),
                    Admission::StillWaking if browser => return waking::page(self.host),
                    Admission::StillWaking => return waking::still_waking(),
                    Admission::Failed(reason) => {
                        eprintln!("{key} could not be woken: {reason}");
                        return waking::could_not_start();
                    }
                }
            }
        };
        // The replica with the fewest requests in flight, held as busy until the answer has been sent.
        let found = moving::replica(self.state, self.route, self.matched, wants_a_page(&request)).await;
        let Some((upstream, at_replica)) = found else {
            if matches!(self.route.moving, Some(RouteMove::Arrived { .. })) && wants_a_page(&request) {
                return waking::moving_page(self.host);
            }
            let mut starting =
                text(StatusCode::SERVICE_UNAVAILABLE, "This app is starting: try again in a moment.");
            starting.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("2"));
            return starting;
        };
        let visitor = request.extensions().get::<Visitor>().map(|visitor| visitor.0);
        let path_and_query = query.map_or_else(|| path.to_owned(), |query| format!("{path}?{query}"));
        proxy::forward(
            Via::App(&self.state.client, &upstream),
            &path_and_query,
            (self.host, self.secure),
            visitor,
            request,
            (in_flight, at_replica),
        )
        .await
    }
}

/// An uptime check, which never wakes an app (decision 0055).
fn is_uptime_check(request: &Request) -> bool {
    request.headers().get(header::USER_AGENT).is_some_and(|agent| agent == weft_domain::UPTIME_USER_AGENT)
}

/// A browser asking for a page, which can be shown one while it waits.
pub(crate) fn wants_a_page(request: &Request) -> bool {
    matches!(*request.method(), Method::GET | Method::HEAD)
        && request
            .headers()
            .get(header::ACCEPT)
            .and_then(|accept| accept.to_str().ok())
            .is_some_and(|accept| accept.contains("text/html"))
}

/// The build's own `404.html` (with status 404), or a plain 404.
pub(crate) async fn not_found(site: Option<&Site>) -> Response {
    let page = match site {
        Some(site) => site.read(&site.root.join("404.html")).await,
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
#[path = "serve_links_tests.rs"]
mod links_tests;

#[cfg(test)]
#[path = "serve_bypass_tests.rs"]
mod bypass_tests;

#[cfg(test)]
#[path = "serve_session_tests.rs"]
mod session_tests;

#[cfg(test)]
#[path = "serve_wake_tests.rs"]
mod wake_tests;

#[cfg(test)]
#[path = "serve_tls_tests.rs"]
pub(crate) mod tls_tests;

#[cfg(test)]
#[path = "serve_share_tests.rs"]
mod share_tests;

#[cfg(test)]
#[path = "serve_output_tests.rs"]
mod output_tests;

#[cfg(test)]
#[path = "serve_middleware_tests.rs"]
mod middleware_tests;

#[cfg(test)]
#[path = "serve_gzip_tests.rs"]
mod gzip_tests;

#[cfg(test)]
#[path = "serve_socket_tests.rs"]
mod socket_tests;

#[cfg(test)]
#[path = "serve_firewall_tests.rs"]
mod firewall_tests;

#[cfg(test)]
#[path = "serve_identity_tests.rs"]
mod identity_tests;

#[cfg(test)]
#[path = "serve_access_tests.rs"]
mod access_tests;

#[cfg(test)]
#[path = "serve_smoke_tests.rs"]
mod smoke_tests;
