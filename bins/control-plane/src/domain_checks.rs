//! Custom domains checked as the control plane runs it (decision 0098): a project's domains side by side, each within
//! the few seconds its resolver and probe allow, and each check kept for `KEPT_FOR`, so a page drawn twice asks
//! once. What only shows a project asks for the last known verdict instead (`last_known`): however old it is, that is
//! the answer, and the domain is looked at again on the side. A check is kept against where production was reached when
//! it was made: once production moves, it is asked again. Nothing is stored: a control plane that starts again asks
//! afresh.

use std::collections::BTreeSet;
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use weft_application::DomainChecks;
use weft_domain::{CustomDomain, DomainStatus, Resolved, TeamId, Timestamp};
use weft_ports::{CertificateProbe, DomainResolver};

use crate::domain_verdicts::{Against, Look, Verdicts};
use crate::side_by_side::side_by_side;
use crate::team_turns::TeamTurns;

/// How long a check is kept before the next read asks again.
pub const KEPT_FOR: Duration = Duration::from_secs(20);

/// The most a call that shows projects waits for the domains nobody has looked at, all of them together.
const WAITED_FOR: Duration = Duration::from_millis(500);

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

/// What checks custom domains, and the checks it keeps. Clones share both.
#[derive(Clone)]
pub struct DomainChecking {
    resolver: Arc<dyn ResolveDomains>,
    probe: Arc<dyn ProbeCertificates>,
    private_published: bool,
    verdicts: Verdicts,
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
            verdicts: Verdicts::default(),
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
        self.verdicts.let_go(now);
        let against = (host.to_owned(), reached.clone());
        let recent = |domain| (!fresh).then(|| self.verdicts.recent(domain, &against, now)).flatten();
        let mut found: Vec<Option<DomainStatus>> = domains.iter().map(recent).collect();
        let looks: Vec<_> = found
            .iter()
            .zip(domains)
            .filter(|(status, _)| status.is_none())
            .map(|(_, domain)| self.made(self.verdicts.begin(domain, &against, now)))
            .collect();
        let looked = side_by_side(&self.turns.of(team), looks).await;
        for (slot, status) in found.iter_mut().filter(|status| status.is_none()).zip(looked) {
            *slot = status;
        }
        let stopped = || DomainStatus::Unchecked { why: "the check stopped before it finished".to_owned() };
        found.into_iter().map(|status| status.unwrap_or_else(stopped)).collect()
    }

    /// The last known verdict on each of `asked`, `team`'s domains with what each is checked against, in the same
    /// order. One older than `KEPT_FOR` is looked at again on the side. One with none is waited for, `WAITED_FOR` at
    /// most for all of them; its look goes on after that, and until it is done there is none.
    pub(crate) async fn last_known(
        &self,
        team: &TeamId,
        asked: &[(&CustomDomain, &Against)],
        now: Timestamp,
    ) -> Vec<Option<DomainStatus>> {
        self.verdicts.let_go(now);
        let (mut looks, mut waits) = (Vec::new(), Vec::new());
        for (domain, against) in asked {
            let to_do = self.verdicts.ask(domain, against, now);
            looks.extend(to_do.look.map(|look| self.made(look)));
            waits.extend(to_do.wait);
        }
        if !looks.is_empty() {
            let turns = self.turns.of(team);
            crate::loops::aside(async move {
                side_by_side(&turns, looks).await;
            });
        }
        let all_over = async {
            for over in &mut waits {
                // Nothing is ever sent: it closes as its look ends, whatever became of that.
                let _ = over.changed().await;
            }
        };
        let _ = tokio::time::timeout(WAITED_FOR, all_over).await;
        asked.iter().map(|(domain, against)| self.verdicts.last(domain, against)).collect()
    }

    /// Lets go of what is kept of `domains`, which were removed.
    pub(crate) fn forget(&self, domains: &[String]) {
        for domain in domains {
            self.verdicts.forget(domain);
        }
    }

    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        self.verdicts.count()
    }

    /// `look` made, and what it finds kept.
    fn made(&self, look: Look) -> impl Future<Output = DomainStatus> + Send + 'static + use<> {
        let resolver = HeldResolver(Arc::clone(&self.resolver));
        let probe = HeldProbe(Arc::clone(&self.probe));
        let private_published = self.private_published;
        async move {
            let checks = DomainChecks { resolver: &resolver, probe: &probe, private_published };
            let status = checks.check(&look.domain, &look.against.0, &look.against.1).await;
            look.keep(status.clone());
            status
        }
    }
}

#[cfg(test)]
#[path = "domain_checks_tests.rs"]
mod tests;
