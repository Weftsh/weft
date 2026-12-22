//! How large a routing table may grow. Every server of a team fetches its team's whole table, so what one project may
//! put in it decides whether the others' changes reach their servers at all.

/// The size from which the control plane says which team's table is growing, while every agent still reads it: none
/// reads less than 10 MB. What a project may add to a table is capped in the domain (`MAX_BYPASS_TOKENS`, `MAX_GRANTEES`,
/// `MAX_SHARE_LINKS`, `MAX_IP_RULES`), but for its routes: one for each branch that was ever built and each custom domain,
/// which nothing caps yet. So a team reaches this only by its number of projects, of branches built and of domains.
pub const LARGE_TABLE: usize = 8 << 20;

#[cfg(test)]
mod tests {
    use weft_domain::{Firewall, MAX_BYPASS_TOKENS, MAX_GRANTEES, MAX_IP_RULES, MAX_SHARE_LINKS};

    use super::*;
    use crate::{BypassDigest, HostRoute, ProjectAccess, ProjectFirewall, RouteEnvironment, RoutingTable};

    /// What one project puts in the table at every cap, each entry at its longest. No field is left to a default: one
    /// added to the table stops this from compiling until somebody says what bounds it.
    fn at_every_cap() -> RoutingTable {
        let project = || format!("prj_{}", "0".repeat(16));
        let mut firewall = Firewall::default();
        for n in 0..MAX_IP_RULES {
            let range =
                weft_domain::IpNet::parse(&format!("2001:db8:{n:x}:1111:2222:3333:4444:5555")).unwrap();
            firewall.set(range, weft_domain::IpAction::Block).unwrap();
        }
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
        };
        RoutingTable {
            // One for each custom domain, and each branch that was ever built: as many as somebody builds.
            routes: vec![route; 100],
            bypass: vec![token; MAX_BYPASS_TOKENS],
            access: vec![access],
            firewalls: vec![ProjectFirewall::of(&project(), &firewall, &[])],
            // The team's own, each once or once for each of its servers, members or projects.
            sign_in: None,
            key: None,
            keys: Vec::new(),
            forwarders: Vec::new(),
            routers: Vec::new(),
            forwarding: Vec::new(),
            edge: None,
            wildcard: None,
            addresses: Vec::new(),
            calls: None,
            // Held as `routes` are: a project's are in one or the other.
            private: Vec::new(),
        }
    }

    #[test]
    fn fifty_projects_at_every_cap_fit_what_every_agent_reads() {
        let one = serde_json::to_vec(&at_every_cap()).unwrap().len();
        assert!(50 * one < LARGE_TABLE, "{one} bytes a project");
    }
}
