//! The team's other routers as this router's table lists them (decision 0167): each server's address and the key its
//! router proves itself with, from the routers it trades visitors with (`routers`) and those carrying calls between
//! the team's apps (`calls`). A server listed with a key is believed about a visitor only as that key proves; one a
//! table names as a forwarder with no key (an agent from before keys) is believed by its address, as before.

use std::net::{IpAddr, SocketAddr};

use weft_contracts::{CallServer, RoutingTable};
use weft_domain::canonical;

use crate::firewall::Loaded;
use crate::state::RouterState;

/// The key the router of the server at `address` proves itself with, by this router's table.
pub(crate) fn key_at(state: &RouterState, address: IpAddr) -> Option<String> {
    let address = canonical(address);
    let find = |table: &Loaded| listed(table).find(|server| canonical(server.address) == address).map(key);
    // A server the table lacks is looked for again in a change another caller is reading, which may add it.
    state.table(find).or_else(|| state.fresh_table(find))
}

/// Whether the server `id` forwards visitors to this one, by this router's table: a move's old server, or an edge server.
pub(crate) fn forwards_here(state: &RouterState, id: &str) -> bool {
    let forwards = |table: &Loaded| {
        listed(table).any(|server| server.id == id && table.forwarders.contains(&server.address))
    };
    state.table(forwards) || state.fresh_table(forwards)
}

/// The forwarders this router believes about a visitor by their address alone: those its table lists no key for.
pub(crate) fn believed_by_address(table: &RoutingTable) -> Vec<IpAddr> {
    let keyed: Vec<IpAddr> = listed(table).map(|server| canonical(server.address)).collect();
    table.forwarders.iter().copied().filter(|address| !keyed.contains(&canonical(*address))).collect()
}

/// The visitor another server named, as `by`, that server, when it named its own loopback or no address at all: no
/// server speaks for a request from this one.
pub(crate) fn named_by(visitor: SocketAddr, by: SocketAddr) -> SocketAddr {
    let ip = canonical(visitor.ip());
    if ip.is_loopback() || ip.is_unspecified() { by } else { visitor }
}

/// Every server the table lists with its router's key.
pub(crate) fn listed(table: &RoutingTable) -> impl Iterator<Item = &CallServer> {
    let calls = table.calls.as_ref().map(|calls| calls.servers.as_slice()).unwrap_or_default();
    table.routers.iter().chain(calls)
}

fn key(server: &CallServer) -> String {
    server.router_key.clone()
}

#[cfg(test)]
#[path = "peers_tests.rs"]
mod tests;
