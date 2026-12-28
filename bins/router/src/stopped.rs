//! What a visitor of an app its team stopped is told (#1828): its hosts have no route in the routing table, which lists
//! them under `stopped` instead. An authority's challenge for one goes on from here as while the app ran
//! (`challenges_go`), but to a spread's servers only until the spread has ended and left. A moved app's names stay as
//! they were, so one may still land here. The app is back when the team starts it, so there is no time to come back
//! after.

use std::net::IpAddr;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use weft_contracts::{RouteMove, RoutingTable, StoppedProject};

use crate::edge::Passing;
use crate::proxy::plain;
use crate::waking;

/// What a table that has no route for a host says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unrouted {
    /// Its app is one this server would serve, had its team not stopped it.
    Stopped,
    /// Another server has its app, which this one passes it on to as an edge server; or, with none, nobody it knows of.
    Elsewhere(Option<Passing>),
}

impl Unrouted {
    /// What `table`, which has no route for `host` and this `pass` for it, says of it.
    pub(crate) fn of(table: &RoutingTable, host: &str, pass: Option<Passing>) -> Self {
        if is_stopped(table, host) { Self::Stopped } else { Self::Elsewhere(pass) }
    }
}

fn is_stopped(table: &RoutingTable, host: &str) -> bool {
    hosts(table).any(|stopped| stopped.eq_ignore_ascii_case(host))
}

/// Of `host`, where its app is stopped: this server's part in the app's move and the app's other servers, by which a
/// challenge goes on from here as by a route's (`challenges::first`).
pub(crate) fn challenges_go(table: &RoutingTable, host: &str) -> Option<(Option<RouteMove>, Vec<IpAddr>)> {
    let mut all = table.stopped.iter().flat_map(StoppedProject::challenged);
    let its = all.find(|(of, _)| of.eq_ignore_ascii_case(host));
    let goes = || its.map(|(_, of)| (of.moving.clone(), of.servers.clone())).unwrap_or_default();
    is_stopped(table, host).then(goes)
}

/// The hosts of the stopped apps this server would serve.
pub(crate) fn hosts(table: &RoutingTable) -> impl Iterator<Item = &String> {
    table.stopped.iter().flat_map(|stopped| &stopped.hosts)
}

/// What `request`, for a stopped app, gets whatever it asks for.
pub(crate) fn answer(request: &Request) -> Response {
    if waking::shows_a_page(request) {
        let said = "Its team stopped it. It is back once they start it again.";
        return waking::staying("This app is stopped", said);
    }
    waking::no_store(plain(StatusCode::SERVICE_UNAVAILABLE, "This app is stopped by its team."))
}

#[cfg(test)]
#[path = "serve_stopped_tests.rs"]
mod tests;
