//! The team's other routers as this router's table lists them (decision 0167): each server's address and the key its
//! router proves itself with, from the routers it trades visitors with (`routers`), those carrying calls between the
//! team's apps (`calls`) and those its services run on or are called from (`services`). A visitor another server names
//! is believed only from the servers the table says forward here (`forwarding`), each by its id and its key, never by
//! an address, which a server says itself and could say of another; one it names with no key (an agent from before
//! keys) is believed by its address, as before. A table from a control plane before `forwarding` names the forwarders'
//! addresses alone, each a server listed at it.

use std::net::{IpAddr, SocketAddr};

use weft_contracts::{CallServer, RoutingTable};
use weft_domain::canonical;

use crate::firewall::Loaded;
use crate::signed_pass;
use crate::state::RouterState;

/// Another of the team's servers as one table has it: where it is, with the key its router proves itself with where that
/// table lists one. Whoever sends something on to a server a table names takes both from that table: the next may name
/// another server and list this one's key no more, and what comes unsigned is closed there (`specs/tla/EdgeLooks.tla`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Peer {
    pub(crate) address: IpAddr,
    key: Option<String>,
}

impl Peer {
    /// The server at `address`, as `table`, which names it, has it.
    pub(crate) fn of(table: &RoutingTable, address: IpAddr) -> Self {
        Self { address, key: listed_at(table, address) }
    }

    /// The server at `address` as the newest table has it: for one that sent something here, which no table named.
    pub(crate) fn now(state: &RouterState, address: IpAddr) -> Self {
        state.table(|table| Self::of(table, address))
    }

    /// The key its router proves itself with: one its table lacks is looked for in a change another caller is reading.
    pub(crate) fn key(&self, state: &RouterState) -> Option<String> {
        self.key.clone().or_else(|| state.fresh_table(|table| listed_at(table, self.address)))
    }
}

/// The key `table` lists for the server at `address`.
fn listed_at(table: &RoutingTable, address: IpAddr) -> Option<String> {
    listed(table).find(|server| canonical(server.address) == canonical(address)).map(key)
}

/// Whether the server `id` forwards visitors to this one, by this router's table: a move's old server, or an edge server.
pub(crate) fn forwards_here(state: &RouterState, id: &str) -> bool {
    let forwards = |table: &Loaded| match table.forwarding.as_slice() {
        [] => listed(table).any(|server| server.id == id && table.forwarders.contains(&server.address)),
        named => named.iter().any(|server| server.id == id),
    };
    state.table(forwards) || state.fresh_table(forwards)
}

/// What one table says of the server a PROXY header came from: whether it is listed, and with which key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Sender {
    /// No forwarder is at its address: nothing it says is believed, signed or not.
    Unlisted,
    /// A forwarder with no key (an agent from before keys), believed by its address.
    Keyless,
    /// A forwarder believed only for what one of these keys signed.
    Keyed(Vec<String>),
}

impl Sender {
    /// The server at `address`, as `table` has it.
    pub(crate) fn of(table: &RoutingTable, address: IpAddr) -> Self {
        if !lists(table, address) {
            return Self::Unlisted;
        }
        let keys = keys_at(table, address);
        if keys.is_empty() { Self::Keyless } else { Self::Keyed(keys) }
    }

    /// The server at `address` as the newest table has it. Only one listed with a key is taken from a table that a
    /// change another caller is reading may replace: that change may add any other, or its key, so it is waited for,
    /// and the whole answer is that one table's (`specs/tla/TableLooks.tla`).
    pub(crate) fn now(state: &RouterState, address: IpAddr) -> Self {
        match state.table(|table| Self::of(table, address)) {
            keyed @ Self::Keyed(_) => keyed,
            Self::Unlisted | Self::Keyless => state.fresh_table(|table| Self::of(table, address)),
        }
    }
}

/// Whether one of `keys` signed the PROXY `header` for this router, at `second` by its clock, or why the last did not.
pub(crate) fn signed_by_one_of(
    state: &RouterState,
    header: &[u8],
    keys: &[String],
    second: u64,
) -> Result<(), String> {
    let own = state.forwarder.hop().ok_or("signed for a key this router does not hold")?.public_key();
    let mut checked = Err("no key to check it with".to_owned());
    for from in keys {
        let by = signed_pass::check(header, from, &own, second);
        checked = by.map_err(|why| format!("{why:?}").to_lowercase());
        if checked.is_ok() {
            break;
        }
    }
    checked
}

/// Whether `table` lists the server at `address` as one that forwards visitors here.
pub(crate) fn lists(table: &RoutingTable, address: IpAddr) -> bool {
    table.forwarders.contains(&address.to_canonical())
}

/// The forwarders this router believes about a visitor by their address alone: those its table lists no key for.
pub(crate) fn believed_by_address(table: &RoutingTable) -> Vec<IpAddr> {
    table.forwarders.iter().copied().filter(|address| keys_at(table, *address).is_empty()).collect()
}

/// The keys of the servers forwarding here from `address`.
fn keys_at(table: &RoutingTable, address: IpAddr) -> Vec<String> {
    let there = |at: IpAddr| canonical(at) == canonical(address);
    if table.forwarding.is_empty() {
        return listed(table).find(|server| there(server.address)).map(key).into_iter().collect();
    }
    let named = table.forwarding.iter().filter(|server| server.address.is_some_and(there));
    named.filter_map(|server| server.router_key.clone()).collect()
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
    let services = table.services.as_ref().map(|services| services.servers.as_slice()).unwrap_or_default();
    table.routers.iter().chain(calls).chain(services)
}

/// Every server whose router may open the channel here, by its id and the key it proves itself with: each the table
/// lists, and each that forwards here from an address another of the team's servers is at.
pub(crate) fn proven(table: &RoutingTable) -> impl Iterator<Item = (&str, &str)> {
    let forwarding = table.forwarding.iter();
    listed(table)
        .map(|server| (server.id.as_str(), server.router_key.as_str()))
        .chain(forwarding.filter_map(|server| Some((server.id.as_str(), server.router_key.as_deref()?))))
}

fn key(server: &CallServer) -> String {
    server.router_key.clone()
}

#[cfg(test)]
#[path = "peers_tests.rs"]
mod tests;
