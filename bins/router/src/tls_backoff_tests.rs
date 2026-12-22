//! After the authority refuses a host, the router asks again after a wait that grows with each refusal in a row:
//! 30 seconds after the first, then 1, 2, 5 and 15 minutes, then an hour at most. A custom domain added before its
//! DNS was made used to wait a flat hour, even once DNS pointed here two minutes later.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::json;
use weft_adapter_fakes::{ManualClock, TestCa};

use weft_ports::Clock;
use weft_ports::{CertError, CertificateAuthority, Dns01, Http01, IssuedCertificate};

use crate::serve::tls_tests::{site, state};

/// An authority that refuses every host while `refusing`, counting what it was asked, and otherwise issues from a
/// test authority.
struct Switchable {
    refusing: AtomicBool,
    asked: AtomicUsize,
    ca: TestCa,
}

impl Switchable {
    fn new(refusing: bool) -> Arc<Self> {
        Arc::new(Self {
            refusing: AtomicBool::new(refusing),
            asked: AtomicUsize::default(),
            ca: TestCa::new().unwrap(),
        })
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

impl CertificateAuthority for Switchable {
    async fn issue(&self, host: &str, http01: &dyn Http01) -> Result<IssuedCertificate, CertError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.refusing.load(Ordering::SeqCst) {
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

const HOSTS: &[&str] = &["shop.example.com"];

#[test]
fn the_wait_grows_from_thirty_seconds_to_an_hour() {
    let waits: Vec<u64> = (1..=8).map(|failures| super::retry_after(failures).as_secs()).collect();
    assert_eq!(waits, [30, 60, 120, 300, 900, 3600, 3600, 3600]);
    assert_eq!(super::retry_after(0), Duration::from_secs(30));
    assert_eq!(super::retry_after(u32::MAX), Duration::from_secs(3600));
}

#[tokio::test]
async fn asks_again_thirty_seconds_after_a_first_refusal_and_backs_off_as_refusals_repeat() {
    let dir = site();
    let authority = Switchable::new(true);
    let clock = Arc::new(ManualClock::at(0));
    let state = state(&dir, Arc::clone(&authority), &clock);
    let hosts = HOSTS.len();
    state.issue_certificates().await;
    assert_eq!(authority.asked(), hosts, "each host asked once");
    // Within the first wait, nothing is asked again.
    clock.advance(Duration::from_secs(29));
    state.issue_certificates().await;
    assert_eq!(authority.asked(), hosts);
    // The waits after the first, second, ... refusal in a row.
    let waits = [30, 60, 120, 300, 900, 3600, 3600];
    let mut refusals = 1;
    for wait in waits {
        // Just before the wait ends, still held.
        let passed = if refusals == 1 { 29 } else { 0 };
        clock.advance(Duration::from_secs(wait - 1 - passed));
        state.issue_certificates().await;
        assert_eq!(authority.asked(), hosts * refusals, "held {wait} s after refusal {refusals}");
        clock.advance(Duration::from_secs(1));
        state.issue_certificates().await;
        refusals += 1;
        assert_eq!(
            authority.asked(),
            hosts * refusals,
            "asked again {wait} s after refusal {}",
            refusals - 1
        );
    }
}

#[tokio::test]
async fn a_domain_whose_dns_is_made_two_minutes_after_it_was_added_gets_its_certificate_within_minutes() {
    let dir = site();
    let authority = Switchable::new(true);
    let clock = Arc::new(ManualClock::at(0));
    let state = state(&dir, Arc::clone(&authority), &clock);
    let certificates = state.certificates.as_ref().unwrap();
    // Added before its DNS points here: refused at 0 s, and again at 30 s and 90 s.
    for at in [0, 30, 90] {
        clock.advance(Duration::from_secs(if at == 0 {
            0
        } else if at == 30 {
            30
        } else {
            60
        }));
        state.issue_certificates().await;
    }
    assert!(!certificates.has("shop.example.com"));
    // DNS points here two minutes after the domain was added.
    clock.advance(Duration::from_secs(30));
    authority.refusing.store(false, Ordering::SeqCst);
    // The third refusal was at 90 s, so the next try is 2 minutes later, at 210 s.
    let mut issued_at = None;
    for second in 120..=210 {
        if second > 120 {
            clock.advance(Duration::from_secs(1));
        }
        state.issue_certificates().await;
        if certificates.has("shop.example.com") {
            issued_at = Some(second);
            break;
        }
    }
    assert_eq!(issued_at, Some(210), "issued minutes after DNS, not an hour later");
}

#[tokio::test]
async fn a_success_starts_the_backoff_again_from_thirty_seconds() {
    let dir = site();
    let authority = Switchable::new(true);
    let clock = Arc::new(ManualClock::at(0));
    let state = state(&dir, Arc::clone(&authority), &clock);
    // Refused three times, so the next wait would be 2 minutes.
    for step in [0, 30, 60] {
        clock.advance(Duration::from_secs(step));
        state.issue_certificates().await;
    }
    let refused = authority.asked();
    assert_eq!(refused, 3 * HOSTS.len());
    // Issued, with a certificate that runs out within the 30 days a renewal starts.
    authority.refusing.store(false, Ordering::SeqCst);
    authority.ca.valid_until(clock.now().plus(Duration::from_secs(24 * 3600)));
    clock.advance(Duration::from_secs(120));
    state.issue_certificates().await;
    assert!(state.certificates.as_ref().unwrap().has("shop.example.com"));
    // The renewal is refused: asked again 30 seconds later, not 2 minutes.
    authority.refusing.store(true, Ordering::SeqCst);
    let before = authority.asked();
    state.issue_certificates().await;
    assert_eq!(authority.asked(), before + HOSTS.len(), "renewal asked and refused");
    clock.advance(Duration::from_secs(29));
    state.issue_certificates().await;
    assert_eq!(authority.asked(), before + HOSTS.len());
    clock.advance(Duration::from_secs(1));
    state.issue_certificates().await;
    assert_eq!(authority.asked(), before + 2 * HOSTS.len(), "asked again 30 s after the refusal");
}

#[tokio::test]
async fn a_host_that_leaves_the_routing_table_and_comes_back_is_asked_for_at_once() {
    let dir = site();
    let authority = Switchable::new(true);
    let clock = Arc::new(ManualClock::at(0));
    let state = state(&dir, Arc::clone(&authority), &clock);
    let routes = |hosts: &[&str]| {
        let routes: Vec<_> = hosts
            .iter()
            .map(|host| json!({"host": host, "project": "prj_1", "revision": "rev_1", "environment": "production"}))
            .collect();
        std::fs::write(
            dir.path().join("routes.json"),
            json!({"addresses": ["95.217.0.50"], "routes": routes}).to_string(),
        )
        .unwrap();
    };
    // Refused three times, so held for 2 minutes.
    for step in [0, 30, 60] {
        clock.advance(Duration::from_secs(step));
        state.issue_certificates().await;
    }
    let refused = authority.asked();
    assert_eq!(refused, 3 * HOSTS.len());
    // The domain is removed, then added again.
    routes(&["shop.weft.test"]);
    state.issue_certificates().await;
    assert_eq!(authority.asked(), refused, "still held");
    routes(HOSTS);
    state.issue_certificates().await;
    assert_eq!(authority.asked(), refused + 1, "asked for at once when it comes back");
    // And its backoff starts again from 30 seconds.
    clock.advance(Duration::from_secs(29));
    state.issue_certificates().await;
    assert_eq!(authority.asked(), refused + 1);
    clock.advance(Duration::from_secs(1));
    state.issue_certificates().await;
    assert_eq!(authority.asked(), refused + 2);
}
