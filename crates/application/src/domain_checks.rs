//! Where a custom domain stands, checked from outside as a visitor's browser finds it (decision 0098): DNS asked
//! first; then, only where the domain points at production, HTTPS asked of one of production's own addresses, never
//! of an address the domain's owner chose, and of a private one only where the operator publishes private addresses.
//! A domain through Cloudflare (decision 0102) has production's own certificate asked for the same way, never
//! Cloudflare's: Cloudflare's Full (strict) mode needs it.

use std::collections::BTreeSet;

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;

use weft_domain::{CustomDomain, DomainStatus, Pointing, can_have_public_certificate, pointing, to_ask};
use weft_ports::{CertificateProbe, DomainResolver};

/// What a check needs: DNS, HTTPS, and whether private addresses are published (decision 0050).
#[derive(Debug)]
pub struct DomainChecks<'a, R, P> {
    pub resolver: &'a R,
    pub probe: &'a P,
    pub private_published: bool,
}

impl<R: DomainResolver, P: CertificateProbe> DomainChecks<'_, R, P> {
    /// Where `domain` stands, for a production whose own name is `host` and which is reached at `reached`.
    pub async fn check(&self, domain: &CustomDomain, host: &str, reached: &BTreeSet<IpAddr>) -> DomainStatus {
        let resolved = match self.resolver.resolve(domain.as_str()).await {
            Ok(resolved) => resolved,
            Err(why) => return DomainStatus::Unchecked { why },
        };
        match pointing(&resolved, host, reached) {
            Pointing::Cloudflare(_) if !can_have_public_certificate(domain.as_str()) => {
                DomainStatus::Cloudflare {
                    why: Some("no public authority issues certificates for its name".to_owned()),
                }
            }
            Pointing::Cloudflare(addresses) => {
                DomainStatus::Cloudflare { why: self.served(domain, &addresses).await.err() }
            }
            Pointing::Nowhere => DomainStatus::Waiting,
            Pointing::Elsewhere(at) => DomainStatus::Elsewhere { at },
            Pointing::Production(_) if !can_have_public_certificate(domain.as_str()) => DomainStatus::Http,
            Pointing::Production(addresses) => match self.served(domain, &addresses).await {
                Ok(()) => DomainStatus::Live,
                Err(why) => DomainStatus::Certificate { why },
            },
        }
    }

    /// Whether production, at one of `addresses` it may be asked at, serves a certificate valid for `domain`.
    async fn served(&self, domain: &CustomDomain, addresses: &[IpAddr]) -> Result<(), String> {
        let address = to_ask(addresses, self.private_published)?;
        self.probe.check(domain.as_str(), address).await
    }
}

#[cfg(test)]
#[path = "domain_checks_tests.rs"]
mod tests;
