//! The certificates the router asks its authority for (decisions 0018, 0101 and 0210): each host it serves, and the
//! previews wildcard where the routing table offers it.

use weft_contracts::{HostRoute, RouteMove, RoutingTable};

use super::RouterState;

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
        // hosts it adds, which would wait for the next pass. Addresses ACME must hit this router at, and Cloudflare
        // hosts, come with it (decision 0210).
        let (routes, wildcard, addresses, cloudflare) = self.fresh_table(|table| {
            let cloudflare: Vec<String> =
                table.firewalls.iter().flat_map(|firewall| firewall.cloudflare.iter().cloned()).collect();
            (table.routes.clone(), table.wildcard.clone(), table.addresses.clone(), cloudflare)
        });
        certificates.set_reachable(addresses);
        certificates.set_cloudflare(cloudflare);
        // The hosts it serves, and those it forwards on, which may reach it by this server's address for as long as it
        // is the team's (decision 0071), whatever build they run now. An app arriving is not reached here yet.
        let hosts = tls_hosts_of(routes.iter());
        // The previews wildcard, where the routing table offers it, proved through the agent (decision 0101).
        let agent = self.lifecycle.as_ref().map(|lifecycle| crate::dns01::ThroughAgent(lifecycle.agent()));
        let dns01 = agent.as_ref().map(|agent| agent as &dyn weft_ports::Dns01);
        let previews = wildcard.as_deref().and_then(|wildcard| wildcard.strip_prefix("*.")).zip(dns01);
        for problem in certificates.issue_for(&hosts, previews, self.clock.now()).await {
            eprintln!("certificate for {problem}");
        }
    }

    /// Hosts from a routing table already in hand (avoids re-reading under the choosing lock).
    pub(crate) fn tls_hosts_from(table: &RoutingTable) -> Vec<String> {
        tls_hosts_of(table.every_route())
    }
}

fn tls_hosts_of<'a>(routes: impl Iterator<Item = &'a HostRoute>) -> Vec<String> {
    let mut hosts: Vec<String> = routes
        .filter(|route| match route.moving {
            Some(RouteMove::Forwarding { .. }) => true,
            _ => crate::moving::served_here(route),
        })
        .map(|route| route.host.to_ascii_lowercase())
        .collect();
    hosts.sort();
    hosts.dedup();
    hosts
}
