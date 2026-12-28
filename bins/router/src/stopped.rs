//! What a visitor of an app its team stopped is told (#1828): its hosts have no route in the routing table, which lists
//! them under `stopped` instead. The app is back when the team starts it, so there is no time to come back after.

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use weft_contracts::RoutingTable;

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
        if hosts(table).any(|stopped| stopped.eq_ignore_ascii_case(host)) {
            Self::Stopped
        } else {
            Self::Elsewhere(pass)
        }
    }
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
