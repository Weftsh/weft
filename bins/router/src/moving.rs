//! Requests for an app moving between servers (decision 0071), as this server's part in the move says. One leaving is
//! held, as during a wake, until it has moved; then, as for one that has moved, each request is sent on to the router
//! at its new server, which decides who may open it, over the channel between routers where both have keys (decision
//! 0167, `hopped`), so the visitor it names is believed from this router alone. One arriving is held too: the server
//! it leaves sends its requests here from the switch, a claim before this server's own table says it arrived. So is
//! one its agent is starting again after the server restarted (decision 0034, `replica`). What waits past the wait a
//! wake has gets a retryable 503, never nothing.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use weft_contracts::{HostRoute, RouteMove, RoutingTable};

use crate::firewall::Visitor;
use crate::forward::Sender;
use crate::https::Secure;
use crate::load::{InFlight, Matched};
use crate::peers::Peer;
use crate::proxy::{self, plain as text};
use crate::serve;
use crate::state::RouterState;
use crate::waking;

/// How often a held request looks again at the routing table, or at the router it is to go to.
pub(crate) const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// Whether this server serves `route` itself: any app but one moving through it that is not here yet, is
/// leaving, or has left.
pub(crate) fn served_here(route: &HostRoute) -> bool {
    route.moving.as_ref().is_none_or(RouteMove::serves_here)
}

/// The moves, by id, whose apps are leaving this server, as `table` says: what comes for them from it on is held
/// (`answer`). A request matched to one before, by the table that served it here, is not: it is finished here, answered
/// once and by the revision the move takes, as one already in flight is. Its app is in `routed` until it is sent on.
pub(crate) fn holding(table: &RoutingTable) -> BTreeSet<String> {
    let leaving = table.every_route().filter_map(|route| route.moving.as_ref());
    leaving
        .filter(|part| matches!(part, RouteMove::Leaving { .. }))
        .map(|part| part.id().to_owned())
        .collect()
}

/// Until when `request`, a visitor's or an app's call, is held for an app that moves: as long as during a wake.
pub(crate) fn held_until(state: &RouterState, request: &Request) -> tokio::time::Instant {
    let (page_after, hard_limit) = state.wake_waits;
    tokio::time::Instant::now() + if serve::wants_a_page(request) { page_after } else { hard_limit }
}

/// What a request for `route`, which this server does not serve, gets, by a table that has the server it names; and whether it was in the end served here
/// (a move cancelled while it was held), so counted as this server's.
pub(crate) async fn answer(
    state: &Arc<RouterState>,
    host: &str,
    (route, mut others): (HostRoute, Vec<Peer>),
    request: Request,
) -> (Response, bool) {
    let browser = serve::wants_a_page(&request);
    // This server's own request (a cron or a job) may be for a private project, which it alone matches.
    let ours = request.extensions().get::<crate::firewall::ThisServer>().is_some();
    let deadline = held_until(state, &request);
    let mut moving = route.moving;
    loop {
        match moving {
            Some(RouteMove::Forwarding { .. }) if let Some(to) = others.first() => {
                match crate::hopped::connect(state, to, host, false).await {
                    Ok(connected) => return (crate::hopped::send_on(connected, host, request).await, false),
                    Err(why) if tokio::time::Instant::now() >= deadline => {
                        let (project, revision) = (&route.project, &route.revision);
                        tracing::error!(
                            host,
                            project,
                            revision,
                            to = %to.address,
                            error = why,
                            "the server an app moved to did not answer"
                        );
                        break;
                    }
                    Err(_) => {}
                }
            }
            Some(RouteMove::Leaving { .. } | RouteMove::Arriving { .. } | RouteMove::Unknown) => {}
            _ => return (not_here(host), false),
        }
        if tokio::time::Instant::now() >= deadline {
            break;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
        match state.match_route(host, ours) {
            // The move ended while the request waited: an edge server passes the app's visitors on from then on.
            Err(pass) => return (crate::edge::pass_late(state, pass, host, request).await, false),
            // The move was cancelled while the request waited: the app runs here again.
            Ok((route, Some(matched), ..)) => {
                return (crate::replaced::for_route(state, host, route, matched, request).await, true);
            }
            Ok((route, None, _, named)) => (moving, others) = (route.moving, named),
        }
    }
    let response = if browser { waking::moving_page(host) } else { waking::still_moving() };
    (response, false)
}

/// The replica of `route`'s app to send a request to, as `RouterState::send_to_replica` chooses it; for an app that has
/// none yet (one that has just moved here, or one its agent is starting again after the server restarted, which it
/// sends the router only once it listens), waited for as during a wake, unless it is `replaced` first. An uptime check
/// is never held: it says how the app is now.
pub(crate) async fn replica(
    state: &RouterState,
    route: &HostRoute,
    matched: &Matched,
    wait: Duration,
    replaced: impl Fn() -> bool,
) -> Option<(String, InFlight)> {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let found = state.send_to_replica(route, matched);
        if found.is_some() || tokio::time::Instant::now() >= deadline || replaced() {
            return found;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// How long `request` waits for a replica its app does not have yet: a browser until it is shown a page, an uptime
/// check not at all, anything else up to the hard limit.
pub(crate) fn replica_wait(state: &RouterState, request: &Request) -> Duration {
    let (page_after, hard_limit) = state.wake_waits;
    if serve::is_uptime_check(request) {
        Duration::ZERO
    } else if serve::wants_a_page(request) {
        page_after
    } else {
        hard_limit
    }
}

/// What a request for `route`'s app on `host` gets when it has no replica after its wait: a browser a page that
/// reloads itself, anything else a retryable 503.
pub(crate) fn not_started(host: &str, route: &HostRoute, browser: bool) -> Response {
    match route.moving {
        Some(RouteMove::Arrived { .. }) if browser => waking::moving_page(host),
        _ if browser => waking::starting_page(host),
        _ => waking::still_starting(),
    }
}

/// An authority's HTTP-01 challenge for the app on `host`, which moved to `to`: asked there in turn, so the router there
/// gets its certificates while the names still point here.
pub(crate) async fn challenge(state: &RouterState, to: IpAddr, host: &str, path: &str) -> Response {
    match crate::challenges::asked_there(state, to, host, path, false).await {
        Ok(answer) => answer,
        Err(why) => {
            tracing::error!(host, %to, error = why, "cannot pass a challenge on to the server an app moved to");
            text(StatusCode::BAD_GATEWAY, "The server this app moved to is not answering.")
        }
    }
}

/// `request` sent on `sender` whole, with who sent it.
pub(crate) async fn send_on(sender: Sender, host: &str, request: Request) -> Response {
    let visitor = request.extensions().get::<Visitor>().map(|visitor| visitor.0);
    let secure = request.extensions().get::<Secure>().is_some();
    let path = request.uri().path_and_query().map_or_else(|| "/".to_owned(), ToString::to_string);
    proxy::to_router(sender, &path, (host, secure), visitor, request).await
}

pub(crate) fn not_here(host: &str) -> Response {
    text(StatusCode::NOT_FOUND, &format!("No app is deployed at {host}."))
}

#[cfg(test)]
#[path = "moving_tests.rs"]
mod tests;
