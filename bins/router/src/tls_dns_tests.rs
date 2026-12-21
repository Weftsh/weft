//! DNS pre-flight before ACME: an unresolvable public name never reaches the authority; once DNS appears it
//! is asked on the next poll; a real ACME refusal after that still uses RETRY_AFTER.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use weft_adapter_fakes::{ManualClock, TestCa};
use weft_ports::{CertError, CertificateAuthority, Dns01, Http01, IssuedCertificate};

use super::tls_dns::SwitchableDns;
use crate::serve::tls_tests::site;
use crate::{Certificates, RouterState};

/// An authority that counts every `issue` call and otherwise issues from a test CA.
struct Counting {
    asked: AtomicUsize,
    ca: TestCa,
}

impl Counting {
    fn new() -> Arc<Self> {
        Arc::new(Self { asked: AtomicUsize::default(), ca: TestCa::new().unwrap() })
    }

    fn asked(&self) -> usize {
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
struct SwitchableCa {
    allow: std::sync::atomic::AtomicBool,
    asked: AtomicUsize,
    ca: TestCa,
}

impl SwitchableCa {
    fn new(allow: bool) -> Arc<Self> {
        Arc::new(Self {
            allow: std::sync::atomic::AtomicBool::new(allow),
            asked: AtomicUsize::default(),
            ca: TestCa::new().unwrap(),
        })
    }

    fn asked(&self) -> usize {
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
        self.ca.issue_wildcard(domain, dns01).await
    }
}

fn with_dns(
    dir: &weft_testkit::TempDir,
    authority: impl CertificateAuthority + 'static,
    dns: impl super::HostDns + 'static,
    clock: &Arc<ManualClock>,
) -> Arc<RouterState> {
    let certificates = Arc::new(Certificates::load(dir.path().join("certs"), authority).with_dns(dns));
    Arc::new(RouterState::new(dir.path()).with_clock(Arc::clone(clock)).with_tls(certificates))
}

#[tokio::test]
async fn an_unresolvable_public_domain_never_asks_the_authority() {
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
    assert!(!state.certificates.as_ref().unwrap().has("shop.example.com"));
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
    let dns = SwitchableDns::new(true);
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
