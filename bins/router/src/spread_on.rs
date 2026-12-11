//! A production spread across its team's servers (decision 0178), as this router takes part in it. A request this
//! router's own replicas of the routed revision cannot serve now (its build is not here yet, or no replica of it is
//! up) is sent on, once, over the channel between routers, to another of the app's servers whose agent says it runs
//! that revision, the home first; and the visitor a request sent on here names is believed only from a server this
//! router's table names among those of the app the request is for. A request that came over the channel, or that an
//! edge server passed here, is never sent on again: it is served, or held while the app starts, where it landed. An
//! authority's challenge this router cannot answer is tried on the app's other servers in turn, marked so that none of
//! them sends it on again.

use std::net::IpAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use weft_contracts::HostRoute;

use crate::load::Matched;
use crate::proxy::{Via, plain as text};
use crate::state::RouterState;

/// Marks an authority's challenge another of the app's routers sent on here, which goes no further: forged, it only
/// keeps a challenge where it landed.
pub(crate) const CHALLENGE_SENT_ON: &str = "x-weft-challenge-sent-on";

/// The answer for a request whose host is `route`'s, matched to its app here: from another of the app's servers when
/// this router's own replicas cannot serve it now and one of those servers takes it, else from this one; and whether
/// it was answered here, so counted as this server's.
pub(crate) async fn answer(
    state: &Arc<RouterState>,
    host: &str,
    route: HostRoute,
    matched: Matched,
    request: Request,
) -> (Response, bool) {
    for to in to(state, &route, &request) {
        match crate::hopped::connect(state, to, host, false).await {
            Ok(connected) => {
                // Served there: it is not this server's to count among the app's requests here.
                drop(matched);
                return (crate::hopped::send_on(connected, host, request).await, false);
            }
            Err(why) => eprintln!("{host}: cannot send a request on to the app's server at {to}: {why}"),
        }
    }
    (crate::serve::for_route(state, host, route, matched, request).await, true)
}

/// The servers to send `request` for `route` on to, in turn: those whose agent says they run the routed revision and
/// whose router's key this router's table lists, the home first; none while this router serves it itself, for a
/// request that may not be sent on, or while this router has no channel to send it over.
fn to(state: &RouterState, route: &HostRoute, request: &Request) -> Vec<IpAddr> {
    let running = route.servers.iter().filter(|server| server.runs(&route.revision));
    let running: Vec<IpAddr> = running.map(|server| server.address).collect();
    let channel = state.forwarder.hop().is_some() && state.forwarder.tls_port().is_some();
    if running.is_empty() || !channel || stays(request) || serves(state, route) {
        return Vec::new();
    }
    running.into_iter().filter(|address| crate::peers::key_at(state, *address).is_some()).collect()
}

/// Whether `request` is served where it is, whatever: another router sent it here, an edge server passed it here,
/// this server asked it (a cron, a job, a smoke test), or an app called it inside its team's networks.
fn stays(request: &Request) -> bool {
    let extensions = request.extensions();
    extensions.get::<crate::edge::Passed>().is_some()
        || extensions.get::<crate::firewall::ThisServer>().is_some()
        || extensions.get::<crate::calls::Internal>().is_some()
}

/// Whether this router can serve `route` now: its build is here and, for an app, a replica of it is up.
fn serves(state: &RouterState, route: &HostRoute) -> bool {
    state.compiled(route).is_ok_and(|compiled| compiled.spec.web().is_none() || state.has_replica(route))
}

/// Whether this router's table names the server `id` among those running the app the host in `headers` is for: its
/// home or a spread of it, which sends on here what its own replicas cannot serve.
pub(crate) fn sends_here(state: &RouterState, headers: &HeaderMap, id: &str) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|host| host.to_str().ok()) else { return false };
    let host = host.split(':').next().unwrap_or(host);
    let names = |table: &crate::firewall::Loaded| {
        let route = table.routes.iter().find(|route| route.host.eq_ignore_ascii_case(host));
        route.is_some_and(|route| route.servers.iter().any(|server| server.id == id))
    };
    // A server the table does not name is looked for again in a change another caller is reading, which may name it.
    state.table(names) || state.fresh_table(names)
}

/// An authority's challenge for `host` this router has no answer to: tried on each of its app's other servers in turn,
/// over plain HTTP as the authority sends it, marked so that none sends it on again. The first answer that is not
/// "No such challenge." is the authority's; one that came marked is not sent on.
pub(crate) async fn challenge(state: &RouterState, host: &str, request: Request) -> Response {
    let none = || text(StatusCode::NOT_FOUND, "No such challenge.");
    if request.headers().contains_key(CHALLENGE_SENT_ON) {
        return none();
    }
    let path = request.uri().path_and_query().map_or("/", |path| path.as_str()).to_owned();
    let servers: Vec<IpAddr> = state.table(|table| {
        let route = table.routes.iter().find(|route| route.host.eq_ignore_ascii_case(host));
        route.map(|route| route.servers.iter().map(|server| server.address).collect()).unwrap_or_default()
    });
    for to in servers {
        let sender = match state.forwarder.connect(to, host, true).await {
            Ok(sender) => sender,
            Err(why) => {
                eprintln!("{host}: cannot pass a challenge on to the app's server at {to}: {why}");
                continue;
            }
        };
        let Ok(asked) = Request::get(&path)
            .header(header::HOST, host)
            .header(CHALLENGE_SENT_ON, HeaderValue::from_static("1"))
            .body(Body::empty())
        else {
            return none();
        };
        let answered = crate::moving::send_on(Via::Router(sender), host, asked).await;
        if answered.status() != StatusCode::NOT_FOUND {
            return answered;
        }
    }
    none()
}

#[cfg(test)]
#[path = "spread_on_tests.rs"]
mod tests;
