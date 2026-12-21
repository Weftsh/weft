//! HTTPS for the hosts this server answers (decision 0018). Certificates are issued on the server: the
//! router answers HTTP-01 on port 80 and keeps each certificate in `<data>/certs/<host>.json`, picked by
//! SNI. It asks for every host whose build is here and that has none, or one with less than 30 days left. A
//! public name with no DNS yet is looked up first and never offered to the authority until it resolves
//! (every 20 s), so pasting a DNS record does not burn Let's Encrypt's failed-validation budget; once DNS
//! resolves it asks at once. A host the authority then refuses waits longer with each refusal (30 s → 1 h).
//! A host that leaves the routing table and comes back is tried at once.
//!
//! Where the routing table offers the previews wildcard, it asks for `*.<previews domain>` first, proved by a
//! DNS-01 value the control plane publishes (decision 0101), and a preview it covers needs nothing of its own;
//! until it has one, or once the authority refuses it, each preview is asked for by HTTP-01 as any host.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use rustls::crypto::ring::sign::any_supported_type;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use serde::{Deserialize, Serialize};
use weft_domain::{Timestamp, can_have_public_certificate};
use weft_ports::{CertError, CertificateAuthority, Dns01, Http01, IssuedCertificate};

#[path = "tls_dns.rs"]
mod tls_dns;
pub use tls_dns::{AlwaysResolves, HostDns, SystemDns};

/// Renew this long before a certificate runs out.
const RENEW_BEFORE: Duration = Duration::from_secs(30 * 24 * 3600);
/// After refusals in a row: 30 s, then 1, 2, 5, 15 minutes, then an hour (calculator.adminremix.com, 19 Dec 2026).
const RETRY_AFTER: [Duration; 6] = [
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(2 * 60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(15 * 60),
    Duration::from_secs(3600),
];
/// While a public name has no A/AAAA yet, how long before looking it up again (no ACME order meanwhile).
const DNS_RETRY: Duration = Duration::from_secs(20);

/// How long to wait after `failures` refusals in a row (at least one).
fn retry_after(failures: u32) -> Duration {
    let step = usize::try_from(failures.saturating_sub(1)).unwrap_or(usize::MAX);
    RETRY_AFTER.get(step).or(RETRY_AFTER.last()).copied().unwrap_or(Duration::from_secs(3600))
}

/// A host the authority refused: when to ask again, and how many times in a row it refused.
#[derive(Clone, Copy)]
struct Refusal {
    until: Timestamp,
    failures: u32,
}
/// A wildcard covers its hosts while it has this long left: one it could not renew in the first half of its
/// last 30 days leaves its hosts to certificates of their own before it runs out.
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

/// The file a certificate for `host` is kept in: a wildcard's `*` is `_` there.
fn file_for(host: &str) -> String {
    match host.strip_prefix("*.") {
        Some(domain) => format!("_.{domain}.json"),
        None => format!("{host}.json"),
    }
}

/// The wildcard that would cover `host`: `*.` and every label of it but its first.
fn wildcard_over(host: &str) -> Option<String> {
    host.split_once('.').map(|(_, domain)| format!("*.{domain}"))
}

/// A certificate as kept on disk.
#[derive(Serialize, Deserialize)]
struct Kept {
    chain_pem: String,
    key_pem: String,
    not_after: u64,
}

struct Loaded {
    key: Arc<CertifiedKey>,
    not_after: Timestamp,
}

/// The server's certificates, its HTTP-01 answers, and the authority that issues them.
pub struct Certificates {
    dir: PathBuf,
    authority: Box<dyn IssueFrom>,
    dns: Box<dyn HostDns>,
    loaded: RwLock<HashMap<String, Loaded>>,
    challenges: Mutex<HashMap<String, String>>,
    /// Hosts the authority refused, and when to ask again and how often it refused in a row.
    refused: Mutex<HashMap<String, Refusal>>,
    /// Public hosts with no DNS yet, and when to look them up again (does not count as an ACME refusal).
    waiting_dns: Mutex<HashMap<String, Timestamp>>,
    /// The hosts of the last pass, to see which left the routing table and which came back.
    asked: Mutex<Option<HashSet<String>>>,
    /// Whether it asks for names a public authority would not issue for: a test authority's (decision 0101).
    any_name: bool,
}

impl std::fmt::Debug for Certificates {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Certificates").field("dir", &self.dir).finish_non_exhaustive()
    }
}

/// The key and chain in `issued`, as rustls serves them.
fn certified(chain_pem: &str, key_pem: &str) -> Result<Arc<CertifiedKey>, String> {
    let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(chain_pem.as_bytes())
        .collect::<Result<_, _>>()
        .map_err(|e| format!("the certificate is not PEM: {e}"))?;
    let key =
        PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).map_err(|e| format!("the key is not PEM: {e}"))?;
    let key = any_supported_type(&key).map_err(|e| format!("the key cannot sign: {e}"))?;
    Ok(Arc::new(CertifiedKey::new(chain, key)))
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
            let kept =
                std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<Kept>(&bytes).ok());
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
            refused: Mutex::default(),
            waiting_dns: Mutex::default(),
            asked: Mutex::default(),
            any_name: false,
        }
    }

    /// Asks for names a public authority would not issue for, such as those under `.localhost`: for a test
    /// authority, which the e2e stack's domains need (`WEFT_ACME_ROOT`, decision 0101). Skips the DNS
    /// pre-flight: those names are not in public DNS.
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

    /// Whether `host` has a certificate to serve, its own or a wildcard's.
    pub fn has(&self, host: &str) -> bool {
        let loaded = self.loaded.read().unwrap_or_else(PoisonError::into_inner);
        loaded.contains_key(host)
            || wildcard_over(host).is_some_and(|wildcard| loaded.contains_key(&wildcard))
    }

    /// Whether `host` (or a wildcard, `*.<domain>`) should be issued a certificate now.
    fn wants(&self, host: &str, now: Timestamp) -> bool {
        let refused = self.refused.lock().unwrap_or_else(PoisonError::into_inner).get(host).copied();
        let waiting = self.waiting_dns.lock().unwrap_or_else(PoisonError::into_inner).get(host).copied();
        let name = host.strip_prefix("*.").unwrap_or(host);
        if refused.is_some_and(|refusal| now < refusal.until)
            || waiting.is_some_and(|until| now < until)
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

    /// Issues what `hosts` lack, one at a time, after the wildcard of `previews` (its domain, and where its DNS-01
    /// values are published) when the routing table offers one. Returns what went wrong, for the log.
    pub async fn issue_for(
        &self,
        hosts: &[String],
        previews: Option<(&str, &dyn Dns01)>,
        now: Timestamp,
    ) -> Vec<String> {
        let mut problems = Vec::new();
        let wildcard = previews.map(|(domain, _)| format!("*.{domain}"));
        self.forget_hosts_gone(hosts, wildcard.as_deref());
        if let Some((domain, dns01)) = previews {
            let wildcard = format!("*.{domain}");
            if self.wants(&wildcard, now) {
                let issued = self.authority.issue_wildcard(domain, dns01).await;
                problems.extend(self.issued(&wildcard, issued, now));
            }
        }
        for host in hosts.iter().filter(|host| self.wants(host, now)) {
            if !self.any_name && !self.dns.resolves(host).await {
                self.waiting_dns
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(host.clone(), now.plus(DNS_RETRY));
                problems.push(format!(
                    "{host}: waiting for DNS to resolve before asking the authority; trying again in {}",
                    said(DNS_RETRY)
                ));
                continue;
            }
            self.waiting_dns.lock().unwrap_or_else(PoisonError::into_inner).remove(host);
            let issued = self.authority.issue(host, self).await;
            problems.extend(self.issued(host, issued, now));
        }
        problems
    }

    /// Forgets the refusals of hosts that left the routing table since the last pass, and of hosts that come back:
    /// a domain removed and added again, or moved here, is tried at once rather than held by an old refusal.
    fn forget_hosts_gone(&self, hosts: &[String], wildcard: Option<&str>) {
        let now: HashSet<String> = hosts.iter().cloned().chain(wildcard.map(str::to_owned)).collect();
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let mut refused = self.refused.lock().unwrap_or_else(PoisonError::into_inner);
        let mut waiting_dns = self.waiting_dns.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(before) = asked.as_ref() {
            refused.retain(|host, _| before.contains(host) && now.contains(host));
            waiting_dns.retain(|host, _| before.contains(host) && now.contains(host));
        }
        *asked = Some(now);
    }

    /// Keeps what the authority issued for `host`, or notes its refusal and when to ask again, later with each
    /// refusal in a row. What went wrong, for the log.
    fn issued(
        &self,
        host: &str,
        issued: Result<IssuedCertificate, CertError>,
        now: Timestamp,
    ) -> Option<String> {
        match issued {
            Ok(issued) => {
                self.refused.lock().unwrap_or_else(PoisonError::into_inner).remove(host);
                self.keep(host, &issued).err().map(|reason| format!("{host}: {reason}"))
            }
            Err(error) => {
                let mut refused = self.refused.lock().unwrap_or_else(PoisonError::into_inner);
                let failures = refused.get(host).map_or(1, |refusal| refusal.failures.saturating_add(1));
                let wait = retry_after(failures);
                refused.insert(host.to_owned(), Refusal { until: now.plus(wait), failures });
                Some(format!("{host}: {error}; trying again in {}", said(wait)))
            }
        }
    }

    /// Serves `issued` for `host` from now on, and keeps it for the next start.
    fn keep(&self, host: &str, issued: &IssuedCertificate) -> Result<(), String> {
        let key = certified(&issued.chain_pem, &issued.key_pem)?;
        let kept = Kept {
            chain_pem: issued.chain_pem.clone(),
            key_pem: issued.key_pem.clone(),
            not_after: issued.not_after.as_millis(),
        };
        write_private(
            &self.dir.join(file_for(host)),
            &serde_json::to_vec(&kept).map_err(|e| e.to_string())?,
        )?;
        let loaded = Loaded { key, not_after: issued.not_after };
        self.loaded.write().unwrap_or_else(PoisonError::into_inner).insert(host.to_owned(), loaded);
        Ok(())
    }
}

/// A wait, for the log: `30 seconds`, `5 minutes`, `an hour`.
fn said(wait: Duration) -> String {
    let seconds = wait.as_secs();
    match seconds {
        3600 => "an hour".to_owned(),
        s if s % 60 == 0 && s >= 120 => format!("{} minutes", s / 60),
        60 => "a minute".to_owned(),
        s => format!("{s} seconds"),
    }
}

/// Writes `bytes` to `path`, readable by this user alone, atomically.
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temp = path.with_extension("json.tmp");
    let written = (|| {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        std::io::Write::write_all(&mut options.open(&temp)?, bytes)?;
        std::fs::rename(&temp, path)
    })();
    written.map_err(|e| format!("cannot keep {}: {e}", path.display()))
}

impl Http01 for Certificates {
    fn put(&self, token: &str, key_authorization: &str) {
        let mut challenges = self.challenges.lock().unwrap_or_else(PoisonError::into_inner);
        challenges.insert(token.to_owned(), key_authorization.to_owned());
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
        // Its own certificate or the wildcard over it, whichever lasts longer: one it no longer renews for itself
        // gives way to the wildcard.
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
