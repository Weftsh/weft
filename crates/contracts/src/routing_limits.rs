//! How large a routing table may grow. Every server of a team fetches its team's whole table, so what one project may
//! put in it decides whether the others' changes reach their servers at all.

/// The size from which the control plane says which team's table is growing, while every agent still reads it: none
/// reads less than 10 MB. What a project may add to a table is capped in the domain (`MAX_BYPASS_TOKENS`, `MAX_GRANTEES`,
/// `MAX_SHARE_LINKS`, `MAX_IP_RULES`), but for its routes: one for each branch that was ever built and each custom domain,
/// which nothing caps yet. So a team reaches this only by its number of projects, of branches built and of domains.
pub const LARGE_TABLE: usize = 8 << 20;

#[cfg(test)]
mod tests {
    use weft_domain::marketplace::{MAX_SERVICE_NAME_LEN, catalog};
    use weft_domain::{
        MAX_BYPASS_TOKENS, MAX_GRANTEES, MAX_IP_RULES, MAX_LIMIT_REQUESTS, MAX_LIMIT_SECONDS, MAX_SHARE_LINKS,
    };

    use super::*;
    use crate::{
        BypassDigest, HostRoute, IpRuleView, ProjectAccess, ProjectFirewall, RateLimitView, RouteEnvironment,
        RouteMove, RoutedService, RoutedServices, RoutingTable, ServiceAddress, ServiceCaller, ServiceLink,
        StoppedChallenges, StoppedProject,
    };

    /// How many routes one project has here: nothing caps them, and this many is a busy project's.
    const ROUTES: usize = 100;

    /// How many other servers one production spreads over here: nothing caps them either.
    const SPREAD: usize = 10;

    /// What one project puts in the table at every cap, each entry at its longest. No field is left to a default or made
    /// by a function: one added to the table, or to what is in it, stops this from compiling until somebody says what
    /// bounds it.
    fn at_every_cap() -> RoutingTable {
        let project = || format!("prj_{}", "0".repeat(16));
        let firewall = ProjectFirewall {
            project: project(),
            rules: vec![
                IpRuleView {
                    range: "2001:db8:1111:2222:3333:4444:5555:6666/128".to_owned(),
                    action: "block".to_owned(),
                };
                MAX_IP_RULES
            ],
            rate_limit: Some(RateLimitView { requests: MAX_LIMIT_REQUESTS, per_seconds: MAX_LIMIT_SECONDS }),
            // Its custom domains again, each of which is a route: no more than those.
            cloudflare: vec!["h".repeat(253); ROUTES],
        };
        let access = ProjectAccess {
            project: project(),
            allowed: vec![format!("team:{}/{}", "o".repeat(39), "t".repeat(100)); MAX_GRANTEES],
            protect_production: true,
            revoked_links: vec![format!("shl_{}", "0".repeat(16)); MAX_SHARE_LINKS],
        };
        let token = BypassDigest {
            project: project(),
            digest: "d".repeat(64),
            scope: "previews-and-production".to_owned(),
        };
        let route = HostRoute {
            host: "h".repeat(253),
            project: project(),
            revision: format!("rev_{}", "0".repeat(16)),
            environment: RouteEnvironment::Preview,
            freeze_after_seconds: Some(900),
            moving: None,
            spread_from: None,
            servers: Vec::new(),
            published: Vec::new(),
            // The most an app may have (decision 0257).
            memory_mb: std::num::NonZeroU64::new(65_536),
            runs_as_production: true,
        };
        // A project is routed or stopped, never both. It is counted as both here, which is more than one can take.
        let stopped = StoppedProject {
            project: project(),
            number: u64::MAX,
            hosts: vec!["h".repeat(253); ROUTES],
            // One for each way its hosts' challenges go: production's, and its previews' while those move. Each host is in
            // one of them.
            challenges: vec![
                StoppedChallenges {
                    hosts: vec![ROUTES; ROUTES / 2],
                    moving: Some(RouteMove::Forwarding {
                        id: format!("mov_{}", "0".repeat(16)),
                        to: std::net::Ipv6Addr::from([0x1111; 8]).into(),
                    }),
                    servers: vec![std::net::Ipv6Addr::from([0x1111; 8]).into(); SPREAD],
                };
                2
            ],
            starts_with: Some(format!("rev_{}", "0".repeat(16))),
        };
        RoutingTable {
            // One for each custom domain, and each branch that was ever built: as many as somebody builds (`ROUTES`).
            routes: vec![route; ROUTES],
            bypass: vec![token; MAX_BYPASS_TOKENS],
            access: vec![access],
            firewalls: vec![firewall],
            // The team's own, each once or once for each of its servers, members or projects.
            sign_in: None,
            key: None,
            keys: Vec::new(),
            forwarders: Vec::new(),
            routers: Vec::new(),
            forwarding: Vec::new(),
            edge: None,
            edge_at: None,
            wildcard: None,
            addresses: Vec::new(),
            calls: None,
            // Held as `routes` are: a project's are in one or the other.
            private: Vec::new(),
            names: [(project(), "n".repeat(weft_domain::MAX_PROJECT_LEN))].into(),
            stopped: vec![stopped],
            services: Some(services_at_every_cap(&project())),
        }
    }

    /// What one project's links to services put there: `at_every_cap`'s part of it.
    fn services_at_every_cap(project: &str) -> RoutedServices {
        let environments = [RouteEnvironment::Production, RouteEnvironment::Preview];
        let service = RoutedService {
            id: format!("svc_{}", "0".repeat(16)),
            name: "n".repeat(MAX_SERVICE_NAME_LEN),
            port: u16::MAX,
            server: format!("srv_{}", "0".repeat(16)),
            links: environments
                .map(|environment| ServiceLink { project: project.to_owned(), environment })
                .into(),
            address: Some(ServiceAddress {
                host: "h".repeat(253),
                // Both are words of the catalog's, and short ones.
                sign_in_name: "n".repeat(40),
                query_parameter: Some("q".repeat(40)),
                digest: format!("sha256:{}", "d".repeat(64)),
                // Its server's, of each family.
                published: vec![std::net::Ipv6Addr::from([0x1111; 8]).into(); 2],
            }),
        };
        let caller = |environment| ServiceCaller {
            project: project.to_owned(),
            environment,
            // Its home, those it spreads to, and both ends of a move.
            servers: vec![format!("srv_{}", "0".repeat(16)); SPREAD + 3],
        };
        RoutedServices {
            to_run: Some("d".repeat(64)),
            // A link is refused where the project reaches another service on the same port, so a project is linked to one
            // service of a template in an environment, and to none that writes no variable.
            services: vec![service; catalog().iter().filter(|of| !of.exports.is_empty()).count()],
            callers: environments.map(caller).into(),
            servers: Vec::new(),
        }
    }

    #[test]
    fn fifty_projects_at_every_cap_fit_what_every_agent_reads() {
        let one = serde_json::to_vec(&at_every_cap()).unwrap().len();
        assert!(50 * one < LARGE_TABLE, "{one} bytes a project");
    }
}
