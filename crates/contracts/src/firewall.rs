//! A project's firewall on the wire (decision 0056): as shown, as changed, and as routers get it.

use serde::{Deserialize, Serialize};
use weft_domain::{Firewall, IpAction, IpNet, IpRule, RateLimit};

/// One rule, as shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct IpRuleView {
    /// One address (`203.0.113.7`) or a range, written as its network (`198.51.100.0/24`).
    pub range: String,
    /// `block` or `allow`.
    pub action: String,
}

/// At most `requests` from each address in `per_seconds`, all at once if they come at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RateLimitView {
    pub requests: u32,
    pub per_seconds: u64,
}

/// A project's firewall, as shown and as each change to it answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct FirewallView {
    pub project: String,
    /// In the order they were added. A block wins over an allow; once any address is allowed, every address no
    /// allow rule covers is refused.
    pub rules: Vec<IpRuleView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limit: Option<RateLimitView>,
    /// Cloudflare is in front of the project's custom domains (decision 0102): they answer Cloudflare's addresses
    /// alone, and Cloudflare is believed about who the visitor is.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub cloudflare: bool,
}

impl FirewallView {
    pub fn of(project: &str, firewall: &Firewall) -> Self {
        Self {
            project: project.to_owned(),
            rules: rules(firewall),
            rate_limit: limit(firewall),
            cloudflare: firewall.cloudflare,
        }
    }
}

/// Cloudflare in front of a project's custom domains, `on` or `off`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetCloudflare {
    pub state: String,
}

/// A range to block, allow or take away, as people write it: `203.0.113.7`, `198.51.100.0/24`, `2001:db8::/32`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangeIpRule {
    pub range: String,
}

/// A rate limit to set: how many requests each address may send in a window, or `off`; and the window, in
/// seconds (60 when left out).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetRateLimit {
    pub requests: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per: Option<String>,
}

/// A project's firewall as routers get it, by project id; projects whose firewall lets everyone in are left
/// out of the routing table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ProjectFirewall {
    pub project: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<IpRuleView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limit: Option<RateLimitView>,
    /// The custom domains Cloudflare is in front of (decision 0102), served to Cloudflare's addresses alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cloudflare: Vec<String>,
}

impl ProjectFirewall {
    /// `domains` are the project's custom domains, which Cloudflare is in front of when its firewall says so.
    pub fn of(project: &str, firewall: &Firewall, domains: &[String]) -> Self {
        Self {
            project: project.to_owned(),
            rules: rules(firewall),
            rate_limit: limit(firewall),
            cloudflare: if firewall.cloudflare { domains.to_vec() } else { Vec::new() },
        }
    }

    /// Whether Cloudflare is in front of `host`, so it answers Cloudflare's addresses alone.
    pub fn behind_cloudflare(&self, host: &str) -> bool {
        self.cloudflare.iter().any(|domain| domain.eq_ignore_ascii_case(host))
    }

    /// The firewall a router enforces; `None` when a rule or the limit does not read (a newer control plane's,
    /// say), which a router takes as refusing everyone rather than letting in whom a rule meant to keep out.
    pub fn firewall(&self) -> Option<Firewall> {
        let rules = self
            .rules
            .iter()
            .map(|rule| {
                Some(IpRule { net: IpNet::parse(&rule.range).ok()?, action: IpAction::parse(&rule.action)? })
            })
            .collect::<Option<Vec<_>>>()?;
        let rate_limit = match self.rate_limit {
            Some(limit) => Some(RateLimit::new(limit.requests, limit.per_seconds).ok()?),
            None => None,
        };
        Some(Firewall { rules, rate_limit, cloudflare: !self.cloudflare.is_empty() })
    }
}

fn rules(firewall: &Firewall) -> Vec<IpRuleView> {
    let view = |r: &IpRule| IpRuleView { range: r.net.to_string(), action: r.action.as_str().to_owned() };
    firewall.rules.iter().map(view).collect()
}

fn limit(firewall: &Firewall) -> Option<RateLimitView> {
    firewall.rate_limit.map(|l| RateLimitView { requests: l.requests(), per_seconds: l.per_seconds() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hands_routers_the_firewall_it_shows_and_nothing_it_cannot_read() {
        let mut firewall = Firewall::default();
        firewall.set(IpNet::parse("198.51.100.0/24").unwrap(), IpAction::Allow).unwrap();
        firewall.rate_limit = RateLimit::new(3, 60).ok();
        let sent = ProjectFirewall::of("prj_1", &firewall, &["shop.example.com".to_owned()]);
        let json = serde_json::to_string(&sent).unwrap();
        assert_eq!(
            json,
            r#"{"project":"prj_1","rules":[{"range":"198.51.100.0/24","action":"allow"}],"rate_limit":{"requests":3,"per_seconds":60}}"#
        );
        assert_eq!(serde_json::from_str::<ProjectFirewall>(&json).unwrap().firewall(), Some(firewall));
        let newer = r#"{"project":"prj_1","rules":[{"range":"country:XX","action":"block"}]}"#;
        assert_eq!(serde_json::from_str::<ProjectFirewall>(newer).unwrap().firewall(), None);
        let challenge = r#"{"project":"prj_1","rules":[{"range":"203.0.113.7","action":"challenge"}]}"#;
        assert_eq!(serde_json::from_str::<ProjectFirewall>(challenge).unwrap().firewall(), None);
    }

    #[test]
    fn names_the_domains_cloudflare_is_in_front_of_only_when_it_is() {
        let domains = ["shop.example.com".to_owned()];
        let mut firewall = Firewall::default();
        assert!(ProjectFirewall::of("prj_1", &firewall, &domains).cloudflare.is_empty());
        firewall.cloudflare = true;
        let sent = ProjectFirewall::of("prj_1", &firewall, &domains);
        let json = serde_json::to_string(&sent).unwrap();
        assert_eq!(json, r#"{"project":"prj_1","cloudflare":["shop.example.com"]}"#);
        let read = serde_json::from_str::<ProjectFirewall>(&json).unwrap();
        assert!(read.behind_cloudflare("Shop.Example.com") && !read.behind_cloudflare("shop.weft.app"));
        assert_eq!(read.firewall(), Some(firewall.clone()));
        let shown = serde_json::to_string(&FirewallView::of("shop", &firewall)).unwrap();
        assert_eq!(shown, r#"{"project":"shop","rules":[],"cloudflare":true}"#);
        firewall.cloudflare = false;
        let shown = serde_json::to_string(&FirewallView::of("shop", &firewall)).unwrap();
        assert_eq!(shown, r#"{"project":"shop","rules":[]}"#, "nothing new for a project that leaves it off");
    }
}
