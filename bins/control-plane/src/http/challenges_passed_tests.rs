//! A server that passes an authority's challenges on to another is one the other knows of (decision 0210): were it not,
//! the other's router would hold a host that DNS leads to the first as one that leads elsewhere, and an app that moved
//! or spread there would wait for its certificate. Held for every pair of servers in a test of a move or a spread.

use std::net::IpAddr;

use axum::Router;
use axum::http::Method;
use weft_contracts::{RouteMove, RoutingTable};

use super::super::tests::{AGENT_TOKEN, call};

/// How many hosts `servers`, each by its id and address, pass challenges on for to one another, once each server
/// passed one is seen to know it.
pub(in super::super) async fn passed_among(app: &Router, servers: &[(&str, &str)]) -> usize {
    let mut tables: Vec<(IpAddr, RoutingTable)> = Vec::new();
    for (id, address) in servers {
        let path = format!("/v1/agent/routes?server={id}");
        let (_, table) = call(app, Method::GET, &path, None, Some(AGENT_TOKEN)).await;
        tables.push((address.parse().unwrap(), serde_json::from_value(table).unwrap()));
    }
    let mut passed = 0;
    for (from, table) in &tables {
        for route in &table.routes {
            // As the router does with a challenge it cannot answer (`challenges`, `spread_on` in weft-router).
            let to: Vec<IpAddr> = match route.moving {
                Some(RouteMove::Forwarding { to, .. }) => vec![to],
                _ => route.servers.iter().map(|server| server.address).collect(),
            };
            for (_, theirs) in tables.iter().filter(|(address, _)| to.contains(address)) {
                let Some(routed) = theirs.routes.iter().find(|r| r.host == route.host) else { continue };
                // One that says nothing of which host it forwards counts as well: its name is asked for at once.
                let known = theirs.challenges_passed_by(routed).any(|address| address == *from)
                    || theirs.forwarders.contains(from);
                assert!(
                    known,
                    "{from} passes challenges for {} on to a server that does not know it",
                    route.host
                );
                passed += 1;
            }
        }
    }
    passed
}
