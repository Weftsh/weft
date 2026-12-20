//! The address a project's production is shown and checked at: its own custom domain once one is verified, else its
//! name on the platform's domain.

use crate::custom_domain::CustomDomain;
use crate::domain_status::DomainStatus;

impl DomainStatus {
    /// Whether visitors reach production on the domain: it is live with a valid certificate, live over HTTP where no
    /// public authority issues one, or through Cloudflare while production serves a certificate valid for it. A
    /// domain still waiting for DNS, pointing elsewhere, without its certificate, or not checked is not.
    pub fn verified(&self) -> bool {
        matches!(self, Self::Live | Self::Http | Self::Cloudflare { why: None })
    }
}

/// The custom domain a project's production is shown at: of those `verified`, the shortest, then the first by name,
/// as `DeployUrls` picks production's address for `VERCEL_PROJECT_PRODUCTION_URL` (Vercel's rule), so the apex wins
/// over its `www`. `None` when none is verified: production is shown at `<project>.<platform domain>`.
pub fn canonical_domain<'a>(domains: impl IntoIterator<Item = (&'a CustomDomain, bool)>) -> Option<&'a str> {
    domains
        .into_iter()
        .filter(|(_, verified)| *verified)
        .map(|(domain, _)| domain.as_str())
        .min_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn domain(text: &str) -> CustomDomain {
        CustomDomain::parse(text, &[]).unwrap()
    }

    #[test]
    fn only_a_domain_visitors_reach_production_on_is_verified() {
        let why = || Some("no certificate".to_owned());
        assert!(DomainStatus::Live.verified());
        assert!(DomainStatus::Http.verified());
        assert!(DomainStatus::Cloudflare { why: None }.verified());
        assert!(!DomainStatus::Cloudflare { why: why() }.verified());
        assert!(!DomainStatus::Waiting.verified());
        assert!(!DomainStatus::Elsewhere { at: "Vercel".to_owned() }.verified());
        assert!(!DomainStatus::Certificate { why: "none".to_owned() }.verified());
        assert!(!DomainStatus::Unchecked { why: "timeout".to_owned() }.verified());
    }

    #[test]
    fn picks_the_shortest_verified_domain_then_the_first_by_name_and_none_when_none_is_verified() {
        let (apex, www, other) = (domain("shop.example"), domain("www.shop.example"), domain("a.shop.test"));
        assert_eq!(canonical_domain([(&www, true), (&apex, true)]), Some("shop.example"));
        assert_eq!(canonical_domain([(&apex, false), (&www, true)]), Some("www.shop.example"));
        assert_eq!(canonical_domain([(&other, true), (&www, true)]), Some("a.shop.test"));
        let (b, a) = (domain("b.shop.example"), domain("a.shop.example"));
        assert_eq!(canonical_domain([(&b, true), (&a, true)]), Some("a.shop.example"));
        assert_eq!(canonical_domain([(&apex, false), (&www, false)]), None);
        assert_eq!(canonical_domain([]), None);
    }
}
