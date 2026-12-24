//! DNS pre-flight before ACME: an unresolvable public name does not reach the authority yet; once DNS appears it
//! is asked on the next poll; a real ACME refusal after that still uses RETRY_AFTER.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use weft_adapter_fakes::{ManualClock, TestCa};
use weft_ports::{CertError, CertificateAuthority, Clock, Dns01, Http01, IssuedCertificate};

use weft_domain::certificate_orders::{Leads, Reached, leads};

use super::tls_dns::SwitchableDns;
use crate::serve::tls_tests::site;
use crate::{Certificates, RouterState};

/// An authority that counts every `issue` call and otherwise issues from a test CA.
pub(super) struct Counting {
    asked: AtomicUsize,
    pub(super) ca: TestCa,
}

impl Counting {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self { asked: AtomicUsize::default(), ca: TestCa::new().unwrap() })
    }

    pub(super) fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

impl CertificateAuthority for Counting {
    async fn issue(&self, host: &str, http01: &dyn Http01) -> Result<IssuedCertificate, CertError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.ca.issue(host, http01).await
    }

    async fn issue_wildcard(&self, domain: &str, dns01: &dyn Dns01) -> Result<IssuedCertificate, CertError> {
        self.ca.issue_wildcard(domain, dns01).await
    }
}

/// Like `Counting`, but refuses until `allow` is set: for ACME backoff after DNS is ready.
pub(super) struct SwitchableCa {
    pub(super) allow: std::sync::atomic::AtomicBool,
    asked: AtomicUsize,
    pub(super) ca: TestCa,
}

impl SwitchableCa {
    pub(super) fn new(allow: bool) -> Arc<Self> {
        Arc::new(Self {
            allow: std::sync::atomic::AtomicBool::new(allow),
            asked: AtomicUsize::default(),
            ca: TestCa::new().unwrap(),
        })
    }

    pub(super) fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

impl CertificateAuthority for SwitchableCa {
    async fn issue(&self, host: &str, http01: &dyn Http01) -> Result<IssuedCertificate, CertError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if !self.allow.load(Ordering::SeqCst) {
            return Err(CertError::Refused {
                host: host.to_owned(),
                detail: "its DNS points elsewhere".to_owned(),
            });
        }
        self.ca.issue(host, http01).await
    }

    async fn issue_wildcard(&self, domain: &str, dns01: &dyn Dns01) -> Result<IssuedCertificate, CertError> {
        if !self.allow.load(Ordering::SeqCst) {
            return Err(CertError::Refused { host: format!("*.{domain}"), detail: "not today".to_owned() });
        }
        self.ca.issue_wildcard(domain, dns01).await
    }
}

pub(super) fn with_dns(
    dir: &weft_testkit::TempDir,
    authority: impl CertificateAuthority + 'static,
    dns: impl super::HostDns + 'static,
    clock: &Arc<ManualClock>,
) -> Arc<RouterState> {
    let certificates = Arc::new(Certificates::load(dir.path().join("certs"), authority).with_dns(dns));
    Arc::new(RouterState::new(dir.path()).with_clock(Arc::clone(clock)).with_tls(certificates))
}

#[tokio::test]
async fn an_unresolvable_public_domain_does_not_ask_the_authority_yet() {
    let dir = site();
    let authority = Counting::new();
    let dns = SwitchableDns::new(false);
    let clock = Arc::new(ManualClock::at(0));
    let state = with_dns(&dir, Arc::clone(&authority), Arc::clone(&dns), &clock);
    for tick in 0..8 {
        if tick > 0 {
            clock.advance(super::DNS_RETRY);
        }
        state.issue_certificates().await;
    }
    // Eight certificate passes, each after the 20 s DNS wait: DNS looked up, ACME never.
    assert!(dns.asked() >= 6, "DNS re-checked across poll ticks, got {}", dns.asked());
    assert_eq!(authority.asked(), 0, "zero Let's Encrypt failed-validation budget burned");
    let certificates = state.certificates.as_ref().unwrap();
    assert!(!certificates.has("shop.example.com"));
    // A spread waits no longer than two minutes for a name with this said of it (decision 0178).
    let status = certificates.status(&["shop.example.com".into()], clock.now());
    assert_eq!((status[0].state.as_str(), status[0].observed.len()), ("waiting_dns", 0));
}

#[tokio::test]
async fn once_dns_resolves_the_next_poll_asks_the_authority_at_once() {
    let dir = site();
    let authority = Counting::new();
    let dns = SwitchableDns::new(false);
    let clock = Arc::new(ManualClock::at(0));
    let state = with_dns(&dir, Arc::clone(&authority), Arc::clone(&dns), &clock);
    state.issue_certificates().await;
    assert_eq!(authority.asked(), 0);
    assert_eq!(dns.asked(), 1);
    // Still within the DNS wait: no second lookup and still no ACME.
    clock.advance(Duration::from_secs(19));
    state.issue_certificates().await;
    assert_eq!(authority.asked(), 0);
    assert_eq!(dns.asked(), 1);
    // DNS appears; the next poll after the wait asks immediately and issues.
    dns.set_ready(true);
    clock.advance(Duration::from_secs(1));
    state.issue_certificates().await;
    assert_eq!(authority.asked(), 1, "asked on the first poll after DNS resolved");
    assert!(state.certificates.as_ref().unwrap().has("shop.example.com"));
}

#[tokio::test]
async fn an_acme_refusal_after_dns_resolves_still_uses_retry_after() {
    let dir = site();
    let authority = SwitchableCa::new(false);
    let dns = SwitchableDns::pointing_at(&[std::net::IpAddr::from([95, 217, 0, 50])]);
    let clock = Arc::new(ManualClock::at(0));
    let state = with_dns(&dir, Arc::clone(&authority), Arc::clone(&dns), &clock);
    state.issue_certificates().await;
    assert_eq!(authority.asked(), 1, "DNS ready, so ACME was asked");
    clock.advance(Duration::from_secs(29));
    state.issue_certificates().await;
    assert_eq!(authority.asked(), 1, "held by RETRY_AFTER, not DNS wait");
    clock.advance(Duration::from_secs(1));
    state.issue_certificates().await;
    assert_eq!(authority.asked(), 2, "asked again 30 s after the ACME refusal");
}

#[tokio::test]
async fn any_name_mode_skips_the_dns_preflight() {
    let dir = site();
    let authority = Counting::new();
    let dns = SwitchableDns::new(false);
    let clock = Arc::new(ManualClock::at(0));
    let certificates = Arc::new(
        Certificates::load(dir.path().join("certs"), Arc::clone(&authority))
            .with_dns(Arc::clone(&dns))
            .asking_for_any_name(),
    );
    let state = Arc::new(RouterState::new(dir.path()).with_clock(Arc::clone(&clock)).with_tls(certificates));
    state.issue_certificates().await;
    assert_eq!(dns.asked(), 0, "test authorities skip DNS");
    assert!(authority.asked() >= 1, "issued without a DNS lookup");
}

/// Puts this router's reachable addresses into `routes.json` so `issue_certificates` applies them (decision 0210).
pub(super) fn with_reachable(dir: &weft_testkit::TempDir, addresses: &[&str]) {
    let path = dir.path().join("routes.json");
    let mut table: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    table["addresses"] = serde_json::json!(addresses);
    std::fs::write(path, table.to_string()).unwrap();
}

fn with_cloudflare(dir: &weft_testkit::TempDir, hosts: &[&str]) {
    let path = dir.path().join("routes.json");
    let mut table: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    table["firewalls"] = serde_json::json!([{
        "project": "prj_1",
        "cloudflare": hosts,
    }]);
    std::fs::write(path, table.to_string()).unwrap();
}

#[tokio::test]
async fn a_host_pointing_only_elsewhere_does_not_ask_the_authority_yet() {
    let elsewhere = std::net::IpAddr::from([93, 184, 216, 34]);
    let dir = site();
    with_reachable(&dir, &["95.217.0.50"]);
    let authority = Counting::new();
    let dns = SwitchableDns::pointing_at(&[elsewhere]);
    let clock = Arc::new(ManualClock::at(0));
    let state = with_dns(&dir, Arc::clone(&authority), Arc::clone(&dns), &clock);
    for tick in 0..5 {
        if tick > 0 {
            clock.advance(super::DNS_RETRY);
        }
        state.issue_certificates().await;
    }
    assert_eq!(
        authority.asked(),
        0,
        "zero Let's Encrypt failedValidation budget while the old host still holds DNS"
    );
    let status = state.certificates.as_ref().unwrap().status(&["shop.example.com".into()], clock.now());
    assert_eq!(status.len(), 1);
    assert_eq!(status[0].state, "waiting_dns");
    assert!(status[0].observed.iter().any(|a| a == "93.184.216.34"), "{status:?}");
    assert!(status[0].expected.iter().any(|a| a == "95.217.0.50"), "{status:?}");
    assert!(
        status[0].detail.as_ref().is_some_and(|d| d.contains("93.184.216.34") && d.contains("95.217.0.50")),
        "{status:?}"
    );
}

#[tokio::test]
async fn once_dns_flips_to_this_router_the_next_poll_asks_at_once() {
    let here = std::net::IpAddr::from([95, 217, 0, 50]);
    let elsewhere = std::net::IpAddr::from([93, 184, 216, 34]);
    let dir = site();
    with_reachable(&dir, &["95.217.0.50"]);
    let authority = Counting::new();
    let dns = SwitchableDns::pointing_at(&[elsewhere]);
    let clock = Arc::new(ManualClock::at(0));
    let state = with_dns(&dir, Arc::clone(&authority), Arc::clone(&dns), &clock);
    state.issue_certificates().await;
    assert_eq!(authority.asked(), 0);
    dns.set_addresses(&[here]);
    clock.advance(super::DNS_RETRY);
    state.issue_certificates().await;
    assert_eq!(authority.asked(), 1, "first ACME order fires cleanly within DNS_RETRY of the cutover");
    assert!(state.certificates.as_ref().unwrap().has("shop.example.com"));
}

#[tokio::test]
async fn cloudflare_proxied_hosts_pass_the_dns_gate_when_the_firewall_says_so() {
    let cloudflare = std::net::IpAddr::from([104, 16, 0, 5]);
    let dir = site();
    with_reachable(&dir, &["95.217.0.50"]);
    with_cloudflare(&dir, &["shop.example.com"]);
    let authority = Counting::new();
    let dns = SwitchableDns::pointing_at(&[cloudflare]);
    let clock = Arc::new(ManualClock::at(0));
    let state = with_dns(&dir, Arc::clone(&authority), Arc::clone(&dns), &clock);
    state.issue_certificates().await;
    assert_eq!(authority.asked(), 1, "Cloudflare anycast is ready when behind_cloudflare");
    assert!(state.certificates.as_ref().unwrap().has("shop.example.com"));
}

#[tokio::test]
async fn cloudflare_anycast_alone_is_asked_for_without_firewall_or_existing_cert() {
    let cloudflare = std::net::IpAddr::from([104, 16, 0, 5]);
    let dir = site();
    with_reachable(&dir, &["95.217.0.50"]);
    let authority = Counting::new();
    let dns = SwitchableDns::pointing_at(&[cloudflare]);
    let clock = Arc::new(ManualClock::at(0));
    let state = with_dns(&dir, Arc::clone(&authority), Arc::clone(&dns), &clock);
    state.issue_certificates().await;
    assert_eq!(authority.asked(), 1, "Cloudflare may lead here: only the authority can tell");
    let status = state.certificates.as_ref().unwrap().status(&["shop.example.com".into()], clock.now());
    assert_eq!(status[0].state, "active");
}

#[tokio::test]
async fn unrelated_non_cloudflare_ips_still_park_in_waiting_dns() {
    let own = std::collections::BTreeSet::from([std::net::IpAddr::from([95, 217, 0, 50])]);
    let nobody = std::collections::BTreeSet::new();
    let led = |address: [u8; 4]| {
        let reached = Reached { own: &own, passing: &nobody, forwarding: &nobody, behind_cloudflare: true };
        leads(&[std::net::IpAddr::from(address)], reached)
    };
    assert_eq!(led([93, 184, 216, 34]), Leads::Elsewhere);
    assert_eq!(led([104, 16, 0, 5]), Leads::Here);
    assert_eq!(led([95, 217, 0, 50]), Leads::Here);
}

#[tokio::test]
async fn status_shows_active_once_a_wildcard_covers_a_waiting_host() {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use weft_ports::{Dns01, Publishing};

    struct MemoryDns01(Mutex<BTreeMap<String, Vec<String>>>);

    impl Dns01 for MemoryDns01 {
        fn publish<'a>(&'a self, name: &'a str, value: &'a str) -> Publishing<'a, Result<(), CertError>> {
            Box::pin(async move {
                self.0.lock().unwrap().entry(name.to_owned()).or_default().push(value.to_owned());
                Ok(())
            })
        }

        fn take_back<'a>(&'a self, name: &'a str, value: &'a str) -> Publishing<'a, ()> {
            Box::pin(async move {
                if let Some(values) = self.0.lock().unwrap().get_mut(name) {
                    values.retain(|kept| kept != value);
                }
            })
        }
    }

    let elsewhere = std::net::IpAddr::from([93, 184, 216, 34]);
    let here = std::net::IpAddr::from([95, 217, 0, 50]);
    let dir = site();
    let dns01 = Arc::new(MemoryDns01(Mutex::default()));
    let lookup = {
        let dns01 = Arc::clone(&dns01);
        move |name: String| {
            let dns01 = Arc::clone(&dns01);
            async move { dns01.0.lock().unwrap().get(&name).cloned().unwrap_or_default() }
        }
    };
    let ca = Arc::new(TestCa::new().unwrap().resolving(lookup));
    let dns = SwitchableDns::pointing_at(&[elsewhere]);
    let clock = Arc::new(ManualClock::at(0));
    let certs = Certificates::load(dir.path().join("certs"), Arc::clone(&ca)).with_dns(Arc::clone(&dns));
    certs.set_reachable([here]);
    let host = "shop.example.com".to_owned();
    certs.issue_for(std::slice::from_ref(&host), None, clock.as_ref()).await;
    assert_eq!(certs.status(std::slice::from_ref(&host), clock.now())[0].state, "waiting_dns");
    certs
        .issue_for(
            std::slice::from_ref(&host),
            Some(("example.com", dns01.as_ref() as &dyn Dns01)),
            clock.as_ref(),
        )
        .await;
    assert!(certs.has("*.example.com"), "wildcard issued after the host waited on DNS");
    let status = certs.status(std::slice::from_ref(&host), clock.now());
    assert_eq!(status[0].state, "active", "wildcard coverage beats a stale waiting_dns: {status:?}");
}

#[tokio::test]
async fn renewing_a_loaded_cert_accepts_cloudflare_anycast_without_firewall() {
    let here = std::net::IpAddr::from([95, 217, 0, 50]);
    let cloudflare = std::net::IpAddr::from([104, 16, 0, 5]);
    let dir = site();
    with_reachable(&dir, &["95.217.0.50"]);
    let authority = Counting::new();
    let dns = SwitchableDns::pointing_at(&[here]);
    let clock = Arc::new(ManualClock::at(0));
    let state = with_dns(&dir, Arc::clone(&authority), Arc::clone(&dns), &clock);
    state.issue_certificates().await;
    assert_eq!(authority.asked(), 1);
    // Shorten the kept certificate so the next pass wants a renewal.
    let path = dir.path().join("certs/shop.example.com.json");
    let mut kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    kept["not_after"] = serde_json::json!(60_000);
    std::fs::write(&path, kept.to_string()).unwrap();
    let renewing = Counting::new();
    let dns = SwitchableDns::pointing_at(&[cloudflare]);
    let certs =
        Certificates::load(dir.path().join("certs"), Arc::clone(&renewing)).with_dns(Arc::clone(&dns));
    certs.set_reachable([here]);
    certs.issue_for(&["shop.example.com".into()], None, clock.as_ref()).await;
    assert_eq!(
        renewing.asked(),
        1,
        "existing cert being renewed allows Cloudflare anycast without a firewall flag"
    );
}
