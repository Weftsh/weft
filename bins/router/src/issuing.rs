//! The certificates the router asks its authority for (decisions 0018 and 0101): each host it serves, and the
//! previews wildcard where the routing table offers it.

use weft_contracts::RouteMove;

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
        // hosts it adds, which would wait for the next pass.
        let (routes, wildcard) = self.fresh_table(|table| (table.routes.clone(), table.wildcard.clone()));
        // The hosts it serves, and those it forwards on, which may reach it by this server's address for as long as it
        // is the team's (decision 0071), whatever build they run now. An app arriving is not reached here yet.
        let mut hosts: Vec<String> = routes
            .iter()
            .filter(|route| match route.moving {
                Some(RouteMove::Forwarding { .. }) => true,
                _ => crate::moving::served_here(route) && self.compiled(route).is_ok(),
            })
            .map(|route| route.host.to_ascii_lowercase())
            .collect();
        hosts.sort();
        hosts.dedup();
        // The previews wildcard, where the routing table offers it, proved through the agent (decision 0101).
        let agent = self.lifecycle.as_ref().map(|lifecycle| crate::dns01::ThroughAgent(lifecycle.agent()));
        let dns01 = agent.as_ref().map(|agent| agent as &dyn weft_ports::Dns01);
        let previews = wildcard.as_deref().and_then(|wildcard| wildcard.strip_prefix("*.")).zip(dns01);
        for problem in certificates.issue_for(&hosts, previews, self.clock.now()).await {
            eprintln!("certificate for {problem}");
        }
    }
}
