//! The certificates the router asks its authority for (decisions 0018, 0101 and 0210): each host it serves, those of
//! stopped apps among them (`stopped`), and the previews wildcard where the routing table offers it.

use std::collections::{BTreeSet, HashMap};
use std::net::IpAddr;

use weft_contracts::{HostRoute, RouteMove, RoutingTable, StoppedProject};

use super::RouterState;
use crate::tls::Problem;

impl RouterState {
    /// Asks for the certificates the hosts whose builds are on this server lack (decision 0018).
    pub async fn issue_certificates(&self) {
        let Some(certificates) = &self.certificates else { return };
        // Nothing is asked for until the agent beside it has answered: the previews wildcard is proved through it, and
        // asking meanwhile for each preview's own certificate would spend the authority's limits on names it covers.
        if self.lifecycle.as_ref().is_some_and(|lifecycle| !lifecycle.has_heard()) {
            return;
        }
        // The newest table, waiting for another caller reading a change to it: the table before the change lacks the
        // hosts it adds, which would wait for the next pass. Where ACME's challenges reach this router comes with it
        // (decision 0210): at its own addresses, at the servers that pass them on, and through Cloudflare. So does where
        // Weft has published its own names.
        let (hosts, wildcard) = self.fresh_table(|table| {
            certificates.set_cloudflare(table.firewalls.iter().flat_map(|firewall| &firewall.cloudflare));
            certificates.set_passing(passing(table), table.forwarders.iter().copied());
            certificates.set_published(published(table));
            certificates.set_edge_at(table.edge_at.clone());
            // An operator who named the proxies in front of this server (decision 0056) has said that DNS leads to
            // them, not to the address its agent calls from.
            let own = self.trusted_proxies.is_empty().then_some(&table.addresses);
            certificates.set_reachable(own.into_iter().flatten().copied());
            (tls_hosts_of(table, table.routes.iter()), table.wildcard.clone())
        });
        // The previews wildcard, where the routing table offers it, proved through the agent (decision 0101).
        let agent = self.lifecycle.as_ref().map(|lifecycle| crate::dns01::ThroughAgent(lifecycle.agent()));
        let dns01 = agent.as_ref().map(|agent| agent as &dyn weft_ports::Dns01);
        let previews = wildcard.as_deref().and_then(|wildcard| wildcard.strip_prefix("*.")).zip(dns01);
        for Problem { host, why } in certificates.issue_for(&hosts, previews, self.clock.as_ref()).await {
            tracing::warn!(host, error = why, "a certificate was not issued, kept or removed");
        }
    }

    /// Hosts from a routing table already in hand (avoids re-reading under the choosing lock).
    pub(crate) fn tls_hosts_from(table: &RoutingTable) -> Vec<String> {
        tls_hosts_of(table, table.every_route())
    }
}

/// By host, the servers that pass an authority's challenge for it on to this one.
fn passing(table: &RoutingTable) -> HashMap<String, BTreeSet<IpAddr>> {
    let mut passing: HashMap<String, BTreeSet<IpAddr>> = HashMap::new();
    for route in &table.routes {
        passing.entry(route.host.to_ascii_lowercase()).or_default().extend(table.challenges_passed_by(route));
    }
    for (host, of) in table.stopped.iter().flat_map(StoppedProject::challenged) {
        let from = table.stopped_challenges_passed_by(of);
        passing.entry(host.to_ascii_lowercase()).or_default().extend(from);
    }
    passing
}

/// By host, the addresses Weft has published it at: only names it has published are in it.
fn published(table: &RoutingTable) -> HashMap<String, BTreeSet<IpAddr>> {
    let mut published: HashMap<String, BTreeSet<IpAddr>> = HashMap::new();
    for route in table.routes.iter().filter(|route| !route.published.is_empty()) {
        published.entry(route.host.to_ascii_lowercase()).or_default().extend(&route.published);
    }
    for address in crate::service_hosts::addresses(table).filter(|address| !address.published.is_empty()) {
        published.entry(address.host.to_ascii_lowercase()).or_default().extend(&address.published);
    }
    published
}

/// The hosts of `table` this router has certificates for: of `routes`, those it serves, and those it forwards on, which
/// may reach it by this server's address for as long as it is the team's (decision 0071), whatever build they run now.
/// An app arriving is not reached here yet. A stopped app's keep theirs, so that it answers at once when it is started.
/// So has the address of each service here, whether or not it runs.
fn tls_hosts_of<'a>(table: &RoutingTable, routes: impl Iterator<Item = &'a HostRoute>) -> Vec<String> {
    let mut hosts: Vec<String> = routes
        .filter(|route| match route.moving {
            Some(RouteMove::Forwarding { .. }) => true,
            _ => crate::moving::served_here(route),
        })
        .map(|route| &route.host)
        .chain(crate::stopped::hosts(table))
        .chain(crate::service_hosts::addresses(table).map(|address| &address.host))
        .map(|host| host.to_ascii_lowercase())
        .collect();
    hosts.sort();
    hosts.dedup();
    hosts
}
