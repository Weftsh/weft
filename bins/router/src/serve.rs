//! One request: which build, then the build's own routes (redirects, the filesystem, rewrites, its functions in
//! `api/`, headers: `routed`), then a file, or the app that serves the build. A build that left `.vercel/output` is
//! routed by its own `config.json` instead (`output`).

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use weft_contracts::{HostRoute, Upstreams};

use crate::admitted::{Admitted, Check, Who};
use crate::calls::Internal;
use crate::challenges::First;
use crate::files::{self, Site};
use crate::firewall::{self, Visitor};
use crate::https::Secure;
use crate::images;
use crate::lifecycle::{Admission, CheckAdmission};
use crate::load::Matched;
use crate::meter::ForApp;
use crate::moving;
use crate::preview::{self, let_in::LetIn};
use crate::proxy::{self, plain as text};
use crate::replaced::Unsent;
use crate::routed;
use crate::state::RouterState;
use crate::waking;

pub(crate) async fn handle(State(state): State<Arc<RouterState>>, mut request: Request) -> Response {
    let host = match crate::entry::enter(&mut request) {
        Ok(host) => host,
        Err(refused) => return refused,
    };
    // An app's call inside its team's networks (decision 0167), which came in on its caller port.
    if let Some(caller) = request.extensions().get::<crate::calls::Caller>().cloned() {
        return crate::calls::answer(&state, &caller, request).await;
    }
    // An edge server sends on a request for an app on another of the team's servers, challenges and all (decision 0086).
    if let Some(to) = crate::edge::to_pass(&state, &host, &request) {
        return crate::edge::send_on(&state, &to, &host, request).await;
    }
    let mut request = match crate::challenges::first(&state, request, &host).await {
        First::Answered(answered) => return answered,
        First::Carry(request) => request,
    };
    let trusted = state.trusted(&request);
    firewall::note_visitor(&mut request, &trusted);
    let ours = firewall::from_ourselves(&state, &host, &request);
    let (route, matched, guard, others) = match state.match_route(&host, ours) {
        Ok(matched) => matched,
        Err(pass) => return crate::edge::pass_late(&state, pass, &host, request).await,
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
            // Sent on to another of a spread production's servers while its replicas here are not up (decision 0178).
            Some(matched) => crate::spread_on::answer(&state, &host, (route, others), matched, request).await,
            // Moving through this server (decision 0071): what it sends on is counted where it is answered.
            None => moving::answer(&state, &host, (route, others), request).await,
        },
    };
    if ours {
        response.extensions_mut().insert(ForApp(app));
    }
    response
}

/// The answer for a request whose host is `route`'s, by that route alone (`replaced::for_route`).
pub(crate) async fn by_route(
    state: &Arc<RouterState>,
    host: &str,
    route: HostRoute,
    matched: Matched,
    mut request: Request,
) -> Response {
    let (method, uri) = (request.method().clone(), request.uri().clone());
    let address = request.extensions().get::<Visitor>().map(|visitor| visitor.0);
    let this_server = request.extensions().get::<firewall::ThisServer>().is_some();
    let call = request.extensions().get::<Internal>().cloned();
    let internal = call.as_ref().map(|call| call.label.as_str());
    let asked =
        preview::Asked { method: &method, uri: &uri, headers: request.headers(), this_server, internal };
    let let_in = LetIn::of(state, &route, &asked);
    let passed = match preview::gate(state, &route, &asked, address) {
        Ok(passed) => passed,
        Err(answered) => return answered,
    };
    let_in.stay_with(&mut request);
    // Before the build's middleware, routes or app see it: what of it is theirs to see, and no more.
    let secure = request.extensions().get::<Secure>().is_some();
    let who = Who { host, secure, person: passed.person.as_deref(), call };
    let request = Admitted::of(state, who, request);
    let compiled = match state.compiled(&route) {
        Ok(compiled) => compiled,
        // The reason (a path on this server) is for the operator's log, never for a visitor.
        Err(reason) => {
            let HostRoute { project, revision, .. } = &route;
            tracing::error!(host, project, revision, reason, "this build cannot be served");
            return text(
                StatusCode::SERVICE_UNAVAILABLE,
                "This app is not ready on this server yet. Try again in a moment.",
            );
        }
    };
    let (app, api) = (compiled.spec.web().is_some(), compiled.spec.api.is_some());
    let nothing = compiled.spec.serves() == weft_domain::Serves::Nothing;
    if !app && !nothing && method != Method::GET && method != Method::HEAD {
        return text(StatusCode::METHOD_NOT_ALLOWED, "static deployments answer GET and HEAD only");
    }
    let site = state.site(&route, &compiled.spec);
    let (route, matched, site) = (&route, &matched, site.as_ref());
    let target = Target { state, route, matched, site, app, api, nothing, host };
    if let Some(settings) = compiled.spec.images.as_ref().filter(|_| uri.path() == images::IMAGE_PATH) {
        return images::answer(&target, &compiled, settings, request).await;
    }
    let (mut response, headers) = routed::answer(&target, &compiled, request).await;
    // By what the app says of its answer, before the deploy's own headers take the place of any it sent.
    let_in.end_with(&mut response);
    finish(&mut response, headers, passed.cookies);
    if method == Method::HEAD {
        *response.body_mut() = Body::empty();
    }
    response
}

/// The deploy's headers for this path, and the cookies the router sets, on whatever answered.
fn finish(response: &mut Response, headers: Vec<(String, String)>, set_cookies: Vec<String>) {
    put_headers(response, headers);
    for cookie in set_cookies {
        if let Ok(cookie) = HeaderValue::try_from(cookie) {
            response.headers_mut().append(header::SET_COOKIE, cookie);
        }
    }
}

/// The deploy's headers for this path on whatever answered.
pub(crate) fn put_headers(response: &mut Response, headers: Vec<(String, String)>) {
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
}

/// What answers a request once the routes have had their say.
pub(crate) struct Target<'a> {
    pub(crate) state: &'a Arc<RouterState>,
    pub(crate) route: &'a HostRoute,
    /// The request, counted as matched to the route's app until it is sent to a replica.
    matched: &'a Matched,
    /// The build's files; none for an app without an output directory, whose checkout is its source.
    pub(crate) site: Option<&'a Site>,
    pub(crate) app: bool,
    /// Its functions are in `api/` (decision 0135): the app answers only the functions the routes name.
    pub(crate) api: bool,
    /// It answers no visitors: it runs only workers or crons (decision 0206).
    nothing: bool,
    pub(crate) host: &'a str,
}

impl<'a> Target<'a> {
    /// What renders a prerendered function's answer behind a stale one (decision 0148): its functions alone.
    pub(crate) const fn behind(
        state: &'a Arc<RouterState>,
        route: &'a HostRoute,
        matched: &'a Matched,
        host: &'a str,
        app: bool,
    ) -> Self {
        Self { state, route, matched, site: None, app, api: false, nothing: false, host }
    }

    /// A file if one is there (Vercel's filesystem phase), else the app, else the build's 404.
    pub(crate) async fn respond(&self, path: &str, query: Option<&str>, request: Admitted) -> Response {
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
        if self.api && !readable && self.site.is_some_and(|site| site.resolve(path).is_some()) {
            return text(StatusCode::METHOD_NOT_ALLOWED, "static files answer GET and HEAD only");
        }
        match (self.nothing, !self.app || self.api) {
            (true, _) => moving::not_here(self.host),
            (false, true) => not_found(self.site).await,
            (false, false) => self.to_app(path, query, request).await,
        }
    }

    /// The function `name`, run by the host the agent writes beside the build, given `path` and `query`.
    pub(crate) async fn function(
        &self,
        name: &str,
        path: &str,
        query: Option<&str>,
        request: Admitted,
    ) -> Response {
        if !self.app {
            return text(StatusCode::BAD_GATEWAY, "This build's functions are not running.");
        }
        match HeaderValue::try_from(name) {
            Ok(name) => self.to_app(path, query, request.calling(name)).await,
            Err(_) => text(StatusCode::BAD_GATEWAY, "This build names a function the router cannot call."),
        }
    }

    /// The app, with `path` and `query`.
    pub(crate) async fn to_app(&self, path: &str, query: Option<&str>, request: Admitted) -> Response {
        if images::only_files(&request) {
            return not_found(None).await;
        }
        // An app stopped for filling the disk stays stopped, whoever asks (decision 0185).
        if self.state.filled_disk(self.route) {
            return waking::filled_disk();
        }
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
                // A render behind a stale answer waits for the app as long as it takes: nobody's browser waits on it.
                let browser = wants_a_page(&request)
                    && request.extensions().get::<crate::prerender::Behind>().is_none();
                let (page_after, hard_limit) = self.state.wake_waits;
                let wait = if browser { page_after } else { hard_limit };
                let key = Upstreams::key(&self.route.project, &self.route.revision);
                match lifecycle.admit(&key, &self.state.clock, wait).await {
                    Admission::Go(guard) => Some(guard),
                    Admission::StillWaking if browser => return waking::page(self.host),
                    Admission::StillWaking => return waking::still_waking(),
                    Admission::Failed(reason) => {
                        let HostRoute { project, revision, .. } = self.route;
                        tracing::error!(project, revision, reason, "an app could not be woken");
                        return waking::could_not_start();
                    }
                }
            }
        };
        // The replica with the fewest requests in flight, held as busy until the answer has been sent.
        let wait = moving::replica_wait(self.state, &request);
        let unsent = request.extensions().get::<Unsent>().cloned();
        let replaced = || unsent.as_ref().is_some_and(|unsent| unsent.replaced(self));
        let found = moving::replica(self.state, self.route, self.matched, wait, replaced).await;
        let Some((upstream, at_replica)) = found else {
            // An app's call is told so in words, whatever it says it takes: nobody is there to see a page.
            let browser = wants_a_page(&request) && request.extensions().get::<Internal>().is_none();
            return moving::not_started(self.host, self.route, browser);
        };
        let path_and_query = query.map_or_else(|| path.to_owned(), |query| format!("{path}?{query}"));
        let app = (&self.state.client, upstream.as_str(), self.route);
        proxy::to_app(app, &path_and_query, self.host, request, (in_flight, at_replica)).await
    }
}

/// An uptime check, which never wakes an app (decision 0055).
pub(crate) fn is_uptime_check(request: &Request) -> bool {
    let agent = request.headers().get(header::USER_AGENT);
    request.extensions().get::<Check>().is_some()
        || agent.is_some_and(|agent| agent == weft_domain::UPTIME_USER_AGENT)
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
        Some(site) => site.missing_page().await,
        None => None,
    };
    match page {
        Some(page) => {
            let kind = [(header::CONTENT_TYPE, "text/html; charset=utf-8")];
            (StatusCode::NOT_FOUND, kind, Body::new(page)).into_response()
        }
        None => text(StatusCode::NOT_FOUND, "Not found."),
    }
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
#[path = "serve_conditions_tests.rs"]
mod conditions_tests;

#[cfg(test)]
#[path = "serve_api_tests.rs"]
mod api_tests;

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
