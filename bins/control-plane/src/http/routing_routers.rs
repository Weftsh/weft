//! The routers a server trades visitors with outside calls, in its routing table (decision 0167): the team's servers
//! forwarding here (a move's source, an edge server), those it forwards to (a move's target, a server its edge passes
//! to) and the other servers serving a production it runs (decision 0178), each with its router's address and key, so
//! a forwarded visitor goes over the channel between them and an edge server's PROXY header is signed with its key. A
//! server whose agent has said no key is left out, and believed by its address alone, as routers were before keys; so
//! is a removed server, and of two that say the same address, or the same key, the one that has said it longest is
//! believed (`weft_domain::held`): never whichever called last, which a server taken over could always be.

use std::collections::BTreeSet;
use std::net::IpAddr;

use weft_contracts::{CallServer, ForwardingServer, RouteMove, RoutingTable};
use weft_domain::{ServerId, ServerRecord, Timestamp, holder_of_address};

/// The servers `ids` name, among the team's `records`, as a table names those forwarding visitors here.
pub(super) fn forwarding(
    ids: &BTreeSet<ServerId>,
    records: &[ServerRecord],
    now: Timestamp,
) -> Vec<ForwardingServer> {
    let named = records.iter().filter(|record| ids.contains(&record.id));
    named
        .map(|record| ForwardingServer {
            id: record.id.to_string(),
            address: record.own_address(records, now),
            router_key: record.own_router_key(records, now).map(str::to_owned),
        })
        .collect()
}

/// The servers among `records` that `table` forwards visitors to or takes them from, each with its router's key.
pub(super) fn routers(table: &RoutingTable, records: &[ServerRecord], now: Timestamp) -> Vec<CallServer> {
    let mut traded: BTreeSet<IpAddr> = table.forwarders.iter().copied().collect();
    traded.extend(table.every_route().filter_map(|route| match route.moving {
        Some(RouteMove::Forwarding { to, .. }) => Some(to),
        _ => None,
    }));
    let passes = table.edge.iter().flat_map(|edge| &edge.passes);
    traded.extend(passes.flat_map(|pass| std::iter::once(pass.to).chain(pass.also.iter().copied())));
    traded.extend(table.every_route().flat_map(|route| route.servers.iter().map(|server| server.address)));
    // One server an address: a router finds a key by the address a connection comes from, so a removed server whose
    // address the cloud gave to the next would otherwise stand beside it with a key nobody holds.
    let mut routers: Vec<CallServer> = traded
        .into_iter()
        .filter_map(|address| {
            let record = holder_of_address(address, records, now)?;
            let router_key = record.own_router_key(records, now)?.to_owned();
            Some(CallServer { id: record.id.to_string(), address, router_key })
        })
        .collect();
    routers.sort_by(|a, b| a.id.cmp(&b.id));
    routers
}

#[cfg(test)]
#[path = "routing_routers_tests.rs"]
mod tests;
