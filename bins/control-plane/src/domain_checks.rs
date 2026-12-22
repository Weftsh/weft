//! Custom domains checked as the control plane runs it (decision 0098): a project's domains side by side, each within
//! the few seconds its resolver and probe allow, and each check kept for `KEPT_FOR`, so a page drawn twice asks
//! once. A check is kept against where production was reached when it was made: once production moves, it is asked
//! again. Nothing is stored: a control plane that starts again asks afresh.

use std::collections::{BTreeSet, HashMap};
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use weft_application::DomainChecks;
use weft_domain::{CustomDomain, DomainStatus, Resolved, TeamId, Timestamp};
use weft_ports::{CertificateProbe, DomainResolver};

use crate::side_by_side::side_by_side;
use crate::team_turns::TeamTurns;

/// How long a check is kept before the next read asks again.
pub const KEPT_FOR: Duration = Duration::from_secs(20);

/// The most domains checked together for one team, and for all: each holds a socket or two and a lookup at the
/// operator's resolver for up to a few seconds, and what one team has checked is never what another waits for.
const EACH_TEAM: usize = 32;
const ALL_TEAMS: usize = 256;

/// DNS as the control plane holds it, behind one object-safe trait.
pub trait ResolveDomains: Send + Sync {
    fn resolve<'a>(
        &'a self,
        domain: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Resolved, String>> + Send + 'a>>;

    fn txt<'a>(
        &'a self,
        name: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<String>, String>> + Send + 'a>>;
}

impl<T: DomainResolver> ResolveDomains for T {
    fn resolve<'a>(
        &'a self,
        domain: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Resolved, String>> + Send + 'a>> {
        Box::pin(DomainResolver::resolve(self, domain))
    }

    fn txt<'a>(
        &'a self,
        name: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<String>, String>> + Send + 'a>> {
        Box::pin(DomainResolver::txt(self, name))
    }
}

/// HTTPS as the control plane holds it, behind one object-safe trait.
pub trait ProbeCertificates: Send + Sync {
    fn check<'a>(
        &'a self,
        domain: &'a str,
        address: IpAddr,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;
}

impl<T: CertificateProbe> ProbeCertificates for T {
    fn check<'a>(
        &'a self,
        domain: &'a str,
        address: IpAddr,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(CertificateProbe::check(self, domain, address))
    }
}

/// The ports over what the control plane holds.
pub struct HeldResolver(Arc<dyn ResolveDomains>);

impl std::fmt::Debug for HeldResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HeldResolver")
    }
}

impl DomainResolver for HeldResolver {
    async fn resolve(&self, domain: &str) -> Result<Resolved, String> {
        self.0.resolve(domain).await
    }

    async fn txt(&self, name: &str) -> Result<Vec<String>, String> {
        self.0.txt(name).await
    }
}

struct HeldProbe(Arc<dyn ProbeCertificates>);

impl CertificateProbe for HeldProbe {
    async fn check(&self, domain: &str, address: IpAddr) -> Result<(), String> {
        self.0.check(domain, address).await
    }
}

/// A check kept: when it was made, where production was reached then, and what it found.
#[derive(Debug, Clone)]
struct Kept {
    at: Timestamp,
    against: (String, BTreeSet<IpAddr>),
    status: DomainStatus,
}

/// What checks custom domains, and the checks it keeps. Clones share both.
#[derive(Clone)]
pub struct DomainChecking {
    resolver: Arc<dyn ResolveDomains>,
    probe: Arc<dyn ProbeCertificates>,
    private_published: bool,
    kept: Arc<Mutex<HashMap<String, Kept>>>,
    turns: Arc<TeamTurns>,
}

impl std::fmt::Debug for DomainChecking {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DomainChecking")
            .field("private_published", &self.private_published)
            .finish_non_exhaustive()
    }
}

impl DomainChecking {
    /// Checks with `resolver` and `probe`, asking a private address of production's over HTTPS only when
    /// `private_published` (the operator's `WEFT_DNS_PRIVATE_ADDRESSES`).
    pub fn new(
        resolver: impl DomainResolver + 'static,
        probe: impl CertificateProbe + 'static,
        private_published: bool,
    ) -> Self {
        Self {
            resolver: Arc::new(resolver),
            probe: Arc::new(probe),
            private_published,
            kept: Arc::default(),
            turns: Arc::new(TeamTurns::new(EACH_TEAM, ALL_TEAMS)),
        }
    }

    /// The resolver the checks ask, which also reads the record that proves a domain is a team's (decision 0182).
    pub fn resolver(&self) -> HeldResolver {
        HeldResolver(Arc::clone(&self.resolver))
    }

    /// Where each of `domains`, a project of `team`'s, stands, in the same order, for a production named `host` and
    /// reached at `reached`: a check kept from within `KEPT_FOR` against the same production where there is one,
    /// unless `fresh`.
    pub async fn statuses(
        &self,
        team: &TeamId,
        domains: &[CustomDomain],
        host: &str,
        reached: &BTreeSet<IpAddr>,
        now: Timestamp,
        fresh: bool,
    ) -> Vec<DomainStatus> {
        let against = (host.to_owned(), reached.clone());
        let mut found: Vec<Option<DomainStatus>> = domains
            .iter()
            .map(|domain| (!fresh).then(|| self.kept(domain, &against, now)).flatten())
            .collect();
        let to_check: Vec<_> =
            (0..).zip(domains).filter(|(at, _)| found.get(*at).is_some_and(Option::is_none)).collect();
        let checks = to_check.iter().map(|(_, domain)| {
            let resolver = HeldResolver(Arc::clone(&self.resolver));
            let probe = HeldProbe(Arc::clone(&self.probe));
            let (domain, against, private_published) =
                ((*domain).clone(), against.clone(), self.private_published);
            async move {
                let checks = DomainChecks { resolver: &resolver, probe: &probe, private_published };
                checks.check(&domain, &against.0, &against.1).await
            }
        });
        let checked = side_by_side(&self.turns.of(team), checks).await;
        for ((at, domain), status) in to_check.into_iter().zip(checked) {
            let Some(status) = status else { continue };
            self.keep(domain, Kept { at: now, against: against.clone(), status: status.clone() });
            if let Some(slot) = found.get_mut(at) {
                *slot = Some(status);
            }
        }
        let stopped = || DomainStatus::Unchecked { why: "the check stopped before it finished".to_owned() };
        found.into_iter().map(|status| status.unwrap_or_else(stopped)).collect()
    }

    /// Keeps a check, and lets go of every one too old to answer with: what is kept is what was asked about lately,
    /// not every domain anyone ever named.
    fn keep(&self, domain: &CustomDomain, check: Kept) {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|_, old| check.at.since(old.at) < KEPT_FOR);
        kept.insert(domain.to_string(), check);
    }

    fn kept(
        &self,
        domain: &CustomDomain,
        against: &(String, BTreeSet<IpAddr>),
        now: Timestamp,
    ) -> Option<DomainStatus> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let found = kept.get(domain.as_str())?;
        let fresh = now.as_millis() >= found.at.as_millis() && now.since(found.at) < KEPT_FOR;
        (fresh && &found.against == against).then(|| found.status.clone())
    }
}

#[cfg(test)]
#[path = "domain_checks_tests.rs"]
mod tests;
