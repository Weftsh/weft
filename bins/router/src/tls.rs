//! HTTPS for the hosts this server answers (decisions 0018 and 0210). Certificates are issued on the server: the
//! router answers HTTP-01 on port 80 and keeps each certificate in `<data>/certs/<host>.json`, picked by SNI. It
//! asks for every host whose build is here and that has none, or one with less than 30 days left. A public name with
//! no DNS yet, or one that still resolves only to other addresses, is looked up first and never offered to the
//! authority until it points here (every 20 s), so pasting a DNS record or a zero-downtime cutover does not burn
//! Let's Encrypt's failed-validation budget; once DNS points here it asks at once. Cloudflare anycast counts as
//! ready when the host is behind Cloudflare or already has a certificate being renewed. A host the authority then
//! refuses waits longer with each refusal (30 s → 1 h). A host that leaves the routing table and comes back is tried
//! at once.
//!
//! Where the routing table offers the previews wildcard, it asks for `*.<previews domain>` first, proved by a
//! DNS-01 value the control plane publishes (decision 0101), and a preview it covers needs nothing of its own;
//! until it has one, or once the authority refuses it, each preview is asked for by HTTP-01 as any host.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::net::IpAddr;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use weft_contracts::TlsHostStatus;
use weft_domain::{Timestamp, can_have_public_certificate};
use weft_ports::{CertError, CertificateAuthority, Dns01, Http01, IssuedCertificate};

#[path = "tls_dns.rs"]
mod tls_dns;
#[path = "tls_keep.rs"]
mod tls_keep;
#[path = "tls_run_out.rs"]
mod tls_run_out;
#[path = "tls_status.rs"]
mod tls_status;

pub use tls_dns::{AlwaysResolves, HostDns, SystemDns};
use tls_dns::{dns_ready, waiting_reason};
use tls_keep::{Loaded, certified, keep, wildcard_over};
use tls_status::{Pending, said};

#[cfg(test)]
pub(crate) use tls_status::{DNS_RETRY, retry_after};

/// Renew this long before a certificate runs out.
const RENEW_BEFORE: Duration = Duration::from_secs(30 * 24 * 3600);
/// A wildcard covers its hosts while it has this long left.
const COVERS_FOR: Duration = Duration::from_secs(15 * 24 * 3600);

/// The authority as the router holds it: whichever adapter it was given, behind one object-safe trait.
pub trait IssueFrom: Send + Sync {
    fn issue<'a>(
        &'a self,
        host: &'a str,
        http01: &'a dyn Http01,
    ) -> Pin<Box<dyn Future<Output = Result<IssuedCertificate, CertError>> + Send + 'a>>;

    fn issue_wildcard<'a>(
        &'a self,
        domain: &'a str,
        dns01: &'a dyn Dns01,
    ) -> Pin<Box<dyn Future<Output = Result<IssuedCertificate, CertError>> + Send + 'a>>;
}

impl<T: CertificateAuthority> IssueFrom for T {
    fn issue<'a>(
        &'a self,
        host: &'a str,
        http01: &'a dyn Http01,
    ) -> Pin<Box<dyn Future<Output = Result<IssuedCertificate, CertError>> + Send + 'a>> {
        Box::pin(CertificateAuthority::issue(self, host, http01))
    }

    fn issue_wildcard<'a>(
        &'a self,
        domain: &'a str,
        dns01: &'a dyn Dns01,
    ) -> Pin<Box<dyn Future<Output = Result<IssuedCertificate, CertError>> + Send + 'a>> {
        Box::pin(CertificateAuthority::issue_wildcard(self, domain, dns01))
    }
}

/// The server's certificates, its HTTP-01 answers, and the authority that issues them.
pub struct Certificates {
    dir: PathBuf,
    authority: Box<dyn IssueFrom>,
    dns: Box<dyn HostDns>,
    loaded: RwLock<HashMap<String, Loaded>>,
    challenges: Mutex<HashMap<String, String>>,
    pending: Pending,
    /// Addresses visitors and ACME reach this router at. Empty in local/dev: any A/AAAA is enough.
    reachable: RwLock<BTreeSet<IpAddr>>,
    /// Custom domains Cloudflare is in front of (decision 0102): their DNS may be Cloudflare anycast alone.
    cloudflare: RwLock<BTreeSet<String>>,
    asked: Mutex<Option<HashSet<String>>>,
    any_name: bool,
}

impl std::fmt::Debug for Certificates {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Certificates").field("dir", &self.dir).finish_non_exhaustive()
    }
}

impl Certificates {
    /// The certificates kept in `dir`, issued from now on by `authority`.
    pub fn load(dir: impl Into<PathBuf>, authority: impl CertificateAuthority + 'static) -> Self {
        let dir = dir.into();
        let mut loaded = HashMap::new();
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
            let host =
                stem.strip_prefix("_.").map_or_else(|| stem.to_owned(), |domain| format!("*.{domain}"));
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let kept = std::fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<tls_keep::Kept>(&bytes).ok());
            match kept.map(|kept| (certified(&kept.chain_pem, &kept.key_pem), kept.not_after)) {
                Some((Ok(key), not_after)) => {
                    loaded.insert(host, Loaded { key, not_after: Timestamp::from_millis(not_after) });
                }
                _ => eprintln!(
                    "{} is not a certificate Weft can serve; it will be issued again",
                    path.display()
                ),
            }
        }
        Self {
            dir,
            authority: Box::new(authority),
            dns: Box::new(SystemDns),
            loaded: RwLock::new(loaded),
            challenges: Mutex::default(),
            pending: Pending::default(),
            reachable: RwLock::default(),
            cloudflare: RwLock::default(),
            asked: Mutex::default(),
            any_name: false,
        }
    }

    /// Asks for names a public authority would not issue for (test authorities; decision 0101). Skips DNS.
    #[must_use]
    pub fn asking_for_any_name(mut self) -> Self {
        self.any_name = true;
        self
    }

    /// Looks hosts up with `dns` before asking the authority (default: the system resolver).
    #[must_use]
    pub fn with_dns(mut self, dns: impl HostDns + 'static) -> Self {
        self.dns = Box::new(dns);
        self
    }

    /// Addresses ACME HTTP-01 must hit this router at. Empty keeps the resolve-only pre-flight (local/dev).
    pub fn set_reachable(&self, addresses: impl IntoIterator<Item = IpAddr>) {
        *self.reachable.write().unwrap_or_else(PoisonError::into_inner) = addresses.into_iter().collect();
    }

    /// Custom domains Cloudflare is in front of (from the routing table's firewalls).
    pub fn set_cloudflare(&self, hosts: impl IntoIterator<Item = impl AsRef<str>>) {
        *self.cloudflare.write().unwrap_or_else(PoisonError::into_inner) =
            hosts.into_iter().map(|h| h.as_ref().to_ascii_lowercase()).collect();
    }

    /// Whether `host` has a certificate to serve, its own or a wildcard's.
    pub fn has(&self, host: &str) -> bool {
        let loaded = self.loaded.read().unwrap_or_else(PoisonError::into_inner);
        loaded.contains_key(host)
            || wildcard_over(host).is_some_and(|wildcard| loaded.contains_key(&wildcard))
    }

    /// Each host's TLS/ACME standing for the agent to send on (decision 0210).
    pub fn status(&self, hosts: &[String], now: Timestamp) -> Vec<TlsHostStatus> {
        let loaded = self.loaded.read().unwrap_or_else(PoisonError::into_inner);
        let mut out = Vec::new();
        for host in hosts {
            // A loaded cert or covering wildcard wins over a stale DNS wait / refusal (previews under `*.domain`).
            let own = loaded.get(host).map(|cert| cert.not_after);
            let covered = wildcard_over(host)
                .and_then(|wildcard| loaded.get(&wildcard).map(|cert| cert.not_after))
                .filter(|&not_after| now.plus(COVERS_FOR) < not_after);
            if let Some(not_after) = own.or(covered) {
                out.push(TlsHostStatus {
                    host: host.clone(),
                    state: "active".to_owned(),
                    detail: None,
                    not_after: Some(not_after.as_millis()),
                    failures: None,
                    retry_at: None,
                    observed: Vec::new(),
                    expected: Vec::new(),
                });
                continue;
            }
            if let Some(wait) = self.pending.dns_wait(host) {
                out.push(TlsHostStatus {
                    host: host.clone(),
                    state: "waiting_dns".to_owned(),
                    detail: Some(wait.detail),
                    not_after: None,
                    failures: None,
                    retry_at: Some(wait.until.as_millis()),
                    observed: wait.observed.iter().map(ToString::to_string).collect(),
                    expected: wait.expected.iter().map(ToString::to_string).collect(),
                });
                continue;
            }
            if let Some(refusal) = self.pending.refusal(host) {
                out.push(TlsHostStatus {
                    host: host.clone(),
                    state: "refused".to_owned(),
                    detail: Some(refusal.detail),
                    not_after: None,
                    failures: Some(refusal.failures),
                    retry_at: Some(refusal.until.as_millis()),
                    observed: Vec::new(),
                    expected: Vec::new(),
                });
            }
        }
        out
    }

    fn wants(&self, host: &str, now: Timestamp) -> bool {
        let refused = self.pending.refusal(host);
        let waiting = self.pending.dns_wait(host);
        let name = host.strip_prefix("*.").unwrap_or(host);
        if refused.is_some_and(|refusal| now < refusal.until)
            || waiting.is_some_and(|wait| now < wait.until)
            || !(self.any_name || can_have_public_certificate(name))
        {
            return false;
        }
        let loaded = self.loaded.read().unwrap_or_else(PoisonError::into_inner);
        let covered = wildcard_over(host)
            .and_then(|wildcard| loaded.get(&wildcard).map(|cert| cert.not_after))
            .is_some_and(|not_after| now.plus(COVERS_FOR) < not_after);
        !covered && loaded.get(host).is_none_or(|cert| cert.not_after < now.plus(RENEW_BEFORE))
    }

    /// Issues what `hosts` lack, one at a time, after the wildcard of `previews` when offered.
    pub async fn issue_for(
        &self,
        hosts: &[String],
        previews: Option<(&str, &dyn Dns01)>,
        now: Timestamp,
    ) -> Vec<String> {
        let mut problems = Vec::new();
        let wildcard = previews.map(|(domain, _)| format!("*.{domain}"));
        self.forget_hosts_gone(hosts, wildcard.as_deref());
        problems.extend(self.forget_run_out(hosts, wildcard.as_deref(), now));
        if let Some((domain, dns01)) = previews {
            let wildcard = format!("*.{domain}");
            if self.wants(&wildcard, now) {
                let issued = self.authority.issue_wildcard(domain, dns01).await;
                problems.extend(self.issued(&wildcard, issued, now));
            }
            if self.has(&wildcard) {
                for host in hosts {
                    if wildcard_over(host).as_deref() == Some(wildcard.as_str()) {
                        self.pending.clear_ok(host);
                    }
                }
            }
        }
        for host in hosts.iter().filter(|host| self.wants(host, now)) {
            if let Some(problem) = self.dns_gate(host, now).await {
                problems.push(problem);
                continue;
            }
            self.pending.clear_dns(host);
            let issued = self.authority.issue(host, self).await;
            problems.extend(self.issued(host, issued, now));
        }
        problems
    }

    /// DNS pre-flight for HTTP-01: no order while unset or pointing only elsewhere (decision 0210).
    async fn dns_gate(&self, host: &str, now: Timestamp) -> Option<String> {
        if self.any_name {
            return None;
        }
        let resolved = self.dns.lookup(host).await;
        let reachable = self.reachable.read().unwrap_or_else(PoisonError::into_inner).clone();
        let behind = self
            .cloudflare
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .any(|h| h.eq_ignore_ascii_case(host));
        let cloudflare_ok = behind || self.has(host);
        if dns_ready(&resolved, &reachable, cloudflare_ok) {
            return None;
        }
        let detail = waiting_reason(host, &resolved, &reachable, &said(tls_status::DNS_RETRY));
        self.pending.wait_dns(host, now, detail.clone(), resolved, &reachable);
        Some(detail)
    }

    fn forget_hosts_gone(&self, hosts: &[String], wildcard: Option<&str>) {
        let now: HashSet<String> = hosts.iter().cloned().chain(wildcard.map(str::to_owned)).collect();
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(before) = asked.as_ref() {
            self.pending.retain_still_asked(before, &now);
        }
        *asked = Some(now);
    }

    fn issued(
        &self,
        host: &str,
        issued: Result<IssuedCertificate, CertError>,
        now: Timestamp,
    ) -> Option<String> {
        match issued {
            Ok(issued) => {
                self.pending.clear_ok(host);
                match keep(&self.dir, host, &issued) {
                    Ok(loaded) => {
                        self.loaded
                            .write()
                            .unwrap_or_else(PoisonError::into_inner)
                            .insert(host.to_owned(), loaded);
                        None
                    }
                    Err(reason) => Some(format!("{host}: {reason}")),
                }
            }
            Err(error) => {
                let detail = error.to_string();
                let (_failures, wait) = self.pending.refuse(host, now, detail.clone());
                Some(format!("{host}: {detail}; trying again in {}", said(wait)))
            }
        }
    }
}

impl Http01 for Certificates {
    fn put(&self, token: &str, key_authorization: &str) {
        self.challenges
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(token.to_owned(), key_authorization.to_owned());
    }

    fn remove(&self, token: &str) {
        self.challenges.lock().unwrap_or_else(PoisonError::into_inner).remove(token);
    }

    fn answer(&self, token: &str) -> Option<String> {
        self.challenges.lock().unwrap_or_else(PoisonError::into_inner).get(token).cloned()
    }
}

impl ResolvesServerCert for Certificates {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let host = hello.server_name()?.to_ascii_lowercase();
        let loaded = self.loaded.read().unwrap_or_else(PoisonError::into_inner);
        let own = loaded.get(&host);
        let wildcard = wildcard_over(&host).and_then(|wildcard| loaded.get(&wildcard));
        [own, wildcard]
            .into_iter()
            .flatten()
            .max_by_key(|cert| cert.not_after)
            .map(|cert| Arc::clone(&cert.key))
    }
}

#[cfg(test)]
#[path = "tls_wildcard_tests.rs"]
mod wildcard_tests;

#[cfg(test)]
#[path = "tls_backoff_tests.rs"]
mod backoff_tests;

#[cfg(test)]
#[path = "tls_dns_tests.rs"]
mod dns_tests;
