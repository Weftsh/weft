//! HTTPS for the hosts this server answers (decisions 0018 and 0210). Certificates are issued on the server: the
//! router answers HTTP-01 on port 80 and keeps each certificate in `<data>/certs/<host>.json`, picked by SNI. It
//! asks for every host whose build is here and that has none, or one with less than 30 days left. A name with no
//! certificate in force is looked up first: one with no DNS yet, or that plainly leads to another server, is looked up
//! again every 20 s and asked for at once when it leads here, so pasting a DNS record or a zero-downtime cutover does
//! not burn Let's Encrypt's failed-validation budget. DNS only delays an order: such a host is asked for once an hour
//! all the same, and a certificate in force is renewed whatever DNS says (`weft_domain::certificate_orders`). A host
//! the authority refuses waits longer with each refusal (30 s → 1 h). A host that leaves the routing table and comes
//! back is tried at once.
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
use weft_domain::certificate_orders::{Leads, Reached, leads};
use weft_domain::{Timestamp, can_have_public_certificate};
use weft_ports::{CertError, CertificateAuthority, Clock, Dns01, Http01, IssuedCertificate};

#[path = "tls_dns.rs"]
mod tls_dns;
#[path = "tls_keep.rs"]
mod tls_keep;
#[path = "tls_run_out.rs"]
mod tls_run_out;
#[path = "tls_status.rs"]
mod tls_status;

pub use tls_dns::{AlwaysResolves, HostDns, SystemDns};
use tls_dns::{LOOKED_UP_AT_ONCE, LOOKUP_LIMIT, look_up};
use tls_keep::{Loaded, Unkept, wildcard_over};
use tls_status::{Looked, Next, Pending, said};

#[cfg(test)]
pub(crate) use tls_dns::SwitchableDns;
#[cfg(test)]
pub(crate) use tls_status::DNS_RETRY;
#[cfg(test)]
pub(crate) use weft_domain::certificate_orders::retry_after;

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

/// Where an authority's challenge reaches this router, as the control plane last said.
#[derive(Default)]
struct ReachedAt {
    /// This server's addresses. With no public one among them (local runs, behind NAT) any A/AAAA is enough to ask.
    own: BTreeSet<IpAddr>,
    /// By host, the servers that pass a challenge for it on here; and those that forward something here.
    passing: HashMap<String, BTreeSet<IpAddr>>,
    forwarding: BTreeSet<IpAddr>,
    /// Custom domains Cloudflare is in front of (decision 0102): their DNS may be Cloudflare anycast alone.
    cloudflare: BTreeSet<String>,
}

/// The server's certificates, its HTTP-01 answers, and the authority that issues them.
pub struct Certificates {
    dir: PathBuf,
    authority: Box<dyn IssueFrom>,
    dns: Arc<dyn HostDns>,
    /// How long one name may take to look up.
    lookup_limit: Duration,
    loaded: RwLock<HashMap<String, Loaded>>, // ast-grep-ignore: shared-map-only-grows -- tls_run_out.rs
    challenges: Mutex<HashMap<String, String>>,
    pending: Pending,
    reached: RwLock<ReachedAt>,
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
            match Loaded::read(&path) {
                Some(kept) => {
                    loaded.insert(host, kept);
                }
                None => eprintln!(
                    "{} is not a certificate Weft can serve; it will be issued again",
                    path.display()
                ),
            }
        }
        Self {
            dir,
            authority: Box::new(authority),
            dns: Arc::new(SystemDns),
            lookup_limit: LOOKUP_LIMIT,
            loaded: RwLock::new(loaded),
            challenges: Mutex::default(),
            pending: Pending::default(),
            reached: RwLock::default(),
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
        self.dns = Arc::new(dns);
        self
    }

    /// Waits no longer than `limit` for a name (tests give one they need not wait out).
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_lookup_limit(mut self, limit: Duration) -> Self {
        self.lookup_limit = limit;
        self
    }

    fn reach(&self, change: impl FnOnce(&mut ReachedAt)) {
        change(&mut self.reached.write().unwrap_or_else(PoisonError::into_inner));
    }

    /// Addresses ACME HTTP-01 must hit this router at. Empty keeps the resolve-only pre-flight (local/dev).
    pub fn set_reachable(&self, addresses: impl IntoIterator<Item = IpAddr>) {
        self.reach(|reached| reached.own = addresses.into_iter().collect());
    }

    /// The servers that pass an authority's challenge on to this router, by the host it is for, and all those that
    /// forward to it.
    pub fn set_passing(
        &self,
        passing: HashMap<String, BTreeSet<IpAddr>>,
        forwarding: impl IntoIterator<Item = IpAddr>,
    ) {
        self.reach(|reached| {
            reached.passing = passing;
            reached.forwarding = forwarding.into_iter().collect();
        });
    }

    /// Custom domains Cloudflare is in front of (from the routing table's firewalls).
    pub fn set_cloudflare(&self, hosts: impl IntoIterator<Item = impl AsRef<str>>) {
        let hosts = hosts.into_iter().map(|h| h.as_ref().to_ascii_lowercase()).collect();
        self.reach(|reached| reached.cloudflare = hosts);
    }

    /// Whether `host` has a certificate to serve, its own or a wildcard's.
    pub fn has(&self, host: &str) -> bool {
        let loaded = self.loaded.read().unwrap_or_else(PoisonError::into_inner);
        loaded.contains_key(host)
            || wildcard_over(host).is_some_and(|wildcard| loaded.contains_key(&wildcard))
    }

    /// When the certificate kept for `name`, a host or a wildcard, runs out.
    fn runs_out(&self, name: &str) -> Option<Timestamp> {
        self.loaded.read().unwrap_or_else(PoisonError::into_inner).get(name).map(|cert| cert.not_after)
    }

    /// When the wildcard over `host` runs out.
    fn wildcard_runs_out(&self, host: &str) -> Option<Timestamp> {
        self.runs_out(&wildcard_over(host)?)
    }

    /// Whether a wildcard serves `host` for long enough yet that it needs nothing of its own.
    fn covered(&self, host: &str, now: Timestamp) -> bool {
        self.wildcard_runs_out(host).is_some_and(|until| now.plus(COVERS_FOR) < until)
    }

    /// Writes again the certificates served from memory alone whose turn it is: a router started now would not have
    /// them, and would spend the few duplicates the authority issues in a week on new ones. What still fails, for the
    /// log.
    fn keep_again(&self, now: Timestamp) -> Vec<String> {
        let loaded = self.loaded.read().unwrap_or_else(PoisonError::into_inner);
        let unkept = loaded.iter().filter_map(|(host, cert)| Some((host.clone(), cert.unkept.clone()?)));
        let again: Vec<_> = unkept.filter(|(_, unkept)| unkept.again <= now).collect();
        drop(loaded);
        let write = |(host, unkept): (String, Unkept)| {
            let unkept = unkept.write(&self.dir, &host, now);
            let problem = unkept.as_ref().map(|unkept| format!("{host}: {}", unkept.why));
            if let Some(cert) = self.loaded.write().unwrap_or_else(PoisonError::into_inner).get_mut(&host) {
                cert.unkept = unkept;
            }
            problem
        };
        again.into_iter().filter_map(write).collect()
    }

    fn wants(&self, host: &str, now: Timestamp) -> bool {
        let name = host.strip_prefix("*.").unwrap_or(host);
        if self.pending.rests(host, now)
            || !(self.any_name || can_have_public_certificate(name))
            || self.covered(host, now)
        {
            return false;
        }
        self.runs_out(host).is_none_or(|until| until < now.plus(RENEW_BEFORE))
    }

    /// Issues what `hosts` lack, one order at a time, after the wildcard of `previews` when offered. An order can take
    /// minutes, so each host's waits are counted by `clock` from when it was looked at, not from when the pass began.
    pub async fn issue_for(
        &self,
        hosts: &[String],
        previews: Option<(&str, &dyn Dns01)>,
        clock: &dyn Clock,
    ) -> Vec<String> {
        let now = clock.now();
        let mut problems = self.keep_again(now);
        let wildcard = previews.map(|(domain, _)| format!("*.{domain}"));
        self.forget_hosts_gone(hosts, wildcard.as_deref());
        problems.extend(self.forget_run_out(hosts, wildcard.as_deref(), now));
        if let Some((domain, dns01)) = previews {
            let wildcard = format!("*.{domain}");
            if self.wants(&wildcard, now) {
                let issued = self.authority.issue_wildcard(domain, dns01).await;
                problems.extend(self.issued(&wildcard, issued, Leads::Here, clock.now()));
            }
        }
        // Only one that serves its hosts for a while yet: a wildcard near its end has them asked for on their own again,
        // and their refusals are counted.
        for host in hosts.iter().filter(|host| self.covered(host, now)) {
            self.pending.clear(host);
        }
        let wanted: Vec<&String> = hosts.iter().filter(|host| self.wants(host, clock.now())).collect();
        for some in wanted.chunks(LOOKED_UP_AT_ONCE) {
            let unproved = some.iter().filter(|host| self.is_looked_up(host, clock.now()));
            let mut resolved = look_up(&self.dns, unproved.copied().cloned(), self.lookup_limit).await;
            for host in some.iter().copied() {
                let looked =
                    resolved.remove(host).map_or_else(Looked::here, |resolved| self.looked(host, resolved));
                match self.pending.judge(host, self.runs_out(host), &looked, clock.now()) {
                    Next::Wait(why) => problems.extend(why),
                    Next::Ask => {
                        let issued = self.authority.issue(host, self).await;
                        problems.extend(self.issued(host, issued, looked.leads, clock.now()));
                    }
                }
            }
        }
        problems
    }

    /// Whether DNS has a say in when `host` is asked for (decision 0210). It has none while a certificate of the host's
    /// own is in force: that one was issued through whatever is in front of this server, which DNS here may not show.
    fn is_looked_up(&self, host: &str, now: Timestamp) -> bool {
        !self.any_name && self.runs_out(host).is_none_or(|until| until <= now)
    }

    /// Where `host` leads, which DNS says is at `resolved`.
    fn looked(&self, host: &str, resolved: Vec<IpAddr>) -> Looked {
        let reached = self.reached.read().unwrap_or_else(PoisonError::into_inner);
        let (own, forwarding, nobody) = (&reached.own, &reached.forwarding, BTreeSet::new());
        let passing = reached.passing.get(host).unwrap_or(&nobody);
        let behind_cloudflare = reached.cloudflare.contains(host);
        let leads = leads(&resolved, Reached { own, passing, forwarding, behind_cloudflare });
        Looked { leads, resolved, expected: own.union(passing).copied().collect() }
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
        led: Leads,
        now: Timestamp,
    ) -> Option<String> {
        // One this router cannot serve is an answer of the authority's like a refusal: asked again at once, it would
        // spend the few duplicates of a certificate the authority issues in a week.
        match issued.map_err(|error| error.to_string()).and_then(|issued| Loaded::of(&issued)) {
            Ok((mut loaded, to_keep)) => {
                self.pending.clear(host);
                loaded.unkept = to_keep.write(&self.dir, host, now);
                let problem = loaded.unkept.as_ref().map(|unkept| format!("{host}: {}", unkept.why));
                self.loaded.write().unwrap_or_else(PoisonError::into_inner).insert(host.to_owned(), loaded);
                problem
            }
            Err(detail) => {
                let wait = self.pending.refuse(host, self.runs_out(host), led, detail.clone(), now);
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

#[cfg(test)]
#[path = "tls_gate_tests.rs"]
mod gate_tests;
