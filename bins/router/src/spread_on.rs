//! A production spread across its team's servers (decision 0178), as this router takes part in it. A request this
//! router's own replicas of the routed revision cannot serve now (its build is not here yet, or no replica of it is
//! up) is sent on, once, over the channel between routers, to another of the app's servers whose agent says it runs
//! that revision, the home first; and the visitor a request sent on here names is believed only from a server this
//! router's table names among those of the app the request is for. A request that came over the channel, or that an
//! edge server passed here, is never sent on again: it is served, or held while the app starts, where it landed. An
//! authority's challenge this router cannot answer is tried on the app's other servers in turn, marked so that none of
//! them sends it on again. While neither this server has the build nor another of the app's takes the request (its
//! router is busy or starting, or this one's table does not list its key yet), the request is held and both are looked
//! at again, as for an app on its way to another server: a visitor is never refused for having asked a moment early.

use std::net::IpAddr;
use std::sync::Arc;

use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use weft_contracts::HostRoute;

use crate::load::Matched;
use crate::moving;
use crate::names::CHALLENGE_SENT_ON;
use crate::proxy::plain as text;
use crate::state::RouterState;

/// The answer for a request whose host is `route`'s, matched to its app here: from another of the app's servers when
/// this router's own replicas cannot serve it now and one of those servers takes it, else from this one; and whether
/// it was answered here, so counted as this server's. While neither can take it, it waits as long as one for a replica
/// does (`moving::replica_wait`), and looks again at the table and at each of those servers.
pub(crate) async fn answer(
    state: &Arc<RouterState>,
    host: &str,
    mut route: HostRoute,
    mut matched: Matched,
    request: Request,
) -> (Response, bool) {
    let wait = moving::replica_wait(state, &request);
    let deadline = tokio::time::Instant::now() + wait;
    // This server's own request (a cron or a job) may be for a private project, which it alone matches.
    let ours = request.extensions().get::<crate::firewall::ThisServer>().is_some();
    loop {
        let mut refused = Vec::new();
        for to in to(state, &route, &request) {
            match crate::hopped::connect(state, to, host, false).await {
                Ok(connected) => {
                    // Served there: it is not this server's to count among the app's requests here.
                    drop(matched);
                    return (crate::hopped::send_on(connected, host, request).await, false);
                }
                Err(why) => refused.push((to, why)),
            }
        }
        let (unbuilt, over) = (lacks_the_build(state, &route), tokio::time::Instant::now() >= deadline);
        // Said once, of the last look, not ten times a second.
        if !unbuilt || over {
            for (to, why) in refused {
                eprintln!("{host}: cannot send a request on to the app's server at {to}: {why}");
            }
        }
        if !unbuilt || wait.is_zero() {
            return (crate::serve::for_route(state, host, route, matched, request).await, true);
        }
        if over {
            return (moving::not_started(host, &route, crate::serve::wants_a_page(&request)), true);
        }
        tokio::time::sleep(moving::LOOK_AGAIN).await;
        match state.match_route(host, ours) {
            None => return (moving::not_here(host), false),
            Some((newer, Some(counted), _)) => (route, matched) = (newer, counted),
            Some((newer, None, _)) => return moving::answer(state, host, newer, request).await,
        }
    }
}

/// Whether `route`'s app is spread over servers of which this one does not have the build yet: another serves it
/// meanwhile, or this one once it has taken the build.
fn lacks_the_build(state: &RouterState, route: &HostRoute) -> bool {
    !route.servers.is_empty() && state.compiled(route).is_err()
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
    let Some(host) = crate::entry::asked_host(headers) else { return false };
    let names = |table: &crate::firewall::Loaded| {
        let route = table.routes.iter().find(|route| route.host.eq_ignore_ascii_case(host.name()));
        route.is_some_and(|route| route.servers.iter().any(|server| server.id == id))
    };
    // A server the table does not name is looked for again in a change another caller is reading, which may name it.
    state.table(names) || state.fresh_table(names)
}

/// An authority's challenge for `host` this router has no answer to: tried on each of its app's other servers in turn,
/// marked so that none sends it on again. The first answer that is not "No such challenge." is the authority's; one that
/// came marked is not sent on.
pub(crate) async fn challenge(state: &RouterState, host: &str, request: Request) -> Response {
    let none = || text(StatusCode::NOT_FOUND, "No such challenge.");
    if request.headers().contains_key(CHALLENGE_SENT_ON) {
        return none();
    }
    let servers: Vec<IpAddr> = state.table(|table| {
        let route = table.routes.iter().find(|route| route.host.eq_ignore_ascii_case(host));
        route.map(|route| route.servers.iter().map(|server| server.address).collect()).unwrap_or_default()
    });
    for to in servers {
        match crate::challenges::asked_there(state, to, host, request.uri().path(), true).await {
            Ok(answered) if answered.status() != StatusCode::NOT_FOUND => return answered,
            Ok(_) => {}
            Err(why) => eprintln!("{host}: cannot pass a challenge on to the app's server at {to}: {why}"),
        }
    }
    none()
}

#[cfg(test)]
#[path = "spread_on_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "spread_on_early_tests.rs"]
mod early_tests;
