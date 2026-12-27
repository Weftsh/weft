//! What decides when the router asks its authority for a host (decision 0210): DNS may delay an order, never forbid
//! it; a server that passes challenges on here counts as here; and no host is asked for faster than its refusals
//! allow, whatever becomes of its certificate.

use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::{Value, json};
use weft_adapter_fakes::ManualClock;
use weft_contracts::TlsHostStatus;
use weft_ports::{CertError, CertificateAuthority, Clock, Dns01, Http01, IssuedCertificate};
use weft_testkit::TempDir;

use super::dns_tests::{SwitchableCa, with_dns, with_reachable};
use super::tls_dns::SwitchableDns;
use crate::RouterState;
use crate::serve::tls_tests::site;

pub(super) const HOST: &str = "shop.example.com";
/// This server's public address, and another address its table names in a test: its app's home, or the server its app
/// left.
pub(super) const HERE: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(95, 217, 0, 50));
pub(super) const OTHER: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(95, 217, 0, 51));
/// Somewhere else on the internet: an old host, or a proxy in front of this server.
const ELSEWHERE: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(93, 184, 216, 34));
pub(super) const CLOUDFLARE: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(104, 16, 0, 5));
/// How often the router looks at its certificates.
pub(super) const PASS: Duration = Duration::from_secs(10);
pub(super) const HOUR: Duration = Duration::from_secs(3600);
pub(super) const DAY: Duration = Duration::from_secs(24 * 3600);

/// A router whose only host a public authority would issue for is `HOST`, reached at `HERE`.
pub(super) struct Rig {
    pub(super) dir: TempDir,
    pub(super) authority: Arc<SwitchableCa>,
    pub(super) dns: Arc<SwitchableDns>,
    pub(super) clock: Arc<ManualClock>,
    pub(super) state: Arc<RouterState>,
}

impl Rig {
    pub(super) fn new(allow: bool, dns: &[IpAddr]) -> Self {
        let dir = site();
        with_reachable(&dir, &["95.217.0.50"]);
        let (authority, dns) = (SwitchableCa::new(allow), SwitchableDns::pointing_at(dns));
        let clock = Arc::new(ManualClock::at(0));
        let state = with_dns(&dir, Arc::clone(&authority), Arc::clone(&dns), &clock);
        Self { dir, authority, dns, clock, state }
    }

    /// Changes what the control plane told this router.
    pub(super) fn told(&self, change: impl FnOnce(&mut Value)) {
        let path = self.dir.path().join("routes.json");
        let mut table: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        change(&mut table);
        std::fs::write(path, table.to_string()).unwrap();
    }

    /// The seconds from now at which the authority was asked, over `span` of the router's passes.
    pub(super) async fn asked_over(&self, span: Duration) -> Vec<u64> {
        let mut at = Vec::new();
        for seconds in (0..span.as_secs()).step_by(usize::try_from(PASS.as_secs()).unwrap()) {
            let before = self.authority.asked();
            self.state.issue_certificates().await;
            let asked = self.authority.asked() - before;
            at.extend(std::iter::repeat_n(seconds, asked));
            self.clock.advance(PASS);
        }
        at
    }

    pub(super) fn status(&self) -> Option<TlsHostStatus> {
        let certificates = self.state.certificates.as_ref().unwrap();
        certificates.status(&[HOST.to_owned()], self.clock.now()).pop()
    }

    /// `HOST` gets a certificate with `left` to run, which is then all anyone issues.
    pub(super) async fn with_a_certificate(&self, left: Duration) {
        self.authority.allow.store(true, Ordering::SeqCst);
        self.authority.ca.valid_until(self.clock.now().plus(DAY * 90));
        self.dns.set_addresses(&[HERE]);
        self.state.issue_certificates().await;
        self.clock.advance(DAY * 90 - left);
        self.authority.allow.store(false, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn renews_a_loaded_certificate_whose_name_resolves_to_a_proxy() {
    let rig = Rig::new(true, &[]);
    rig.with_a_certificate(DAY * 20).await;
    rig.dns.set_addresses(&[ELSEWHERE]);
    let asked = rig.asked_over(Duration::from_secs(100)).await;
    assert_eq!(
        asked,
        [0, 30, 90],
        "a certificate in force is renewed as its refusals allow, whatever DNS names"
    );
}

#[tokio::test]
async fn a_parked_host_is_still_asked_for_once_an_hour() {
    for dns in [&[ELSEWHERE][..], &[]] {
        let rig = Rig::new(false, dns);
        let asked = rig.asked_over(HOUR * 3 + PASS * 6).await;
        assert_eq!(asked, [3600, 7200, 10800], "DNS says {dns:?}: held for an hour, and never for good");
        // However many of those were refused, DNS pointing here at last is answered at once.
        rig.dns.set_addresses(&[HERE]);
        let asked = rig.asked_over(Duration::from_secs(60)).await;
        assert!(asked.first().is_some_and(|first| *first <= 20), "{asked:?}");
    }
}

#[tokio::test]
async fn an_app_that_moved_here_gets_its_certificate_while_dns_still_names_the_server_it_left() {
    let rig = Rig::new(true, &[OTHER]);
    rig.told(|table| {
        table["forwarders"] = json!([OTHER]);
        table["routes"][0]["moving"] = json!({"part": "arrived", "id": "mov_1"});
    });
    rig.state.issue_certificates().await;
    assert_eq!(rig.authority.asked(), 1, "the server it left passes the challenge on here (decision 0071)");
    // Long after, a domain its owner left on that server's address is forwarded on still, and nothing here says so.
    let rig = Rig::new(false, &[OTHER]);
    rig.told(|table| table["forwarders"] = json!([OTHER]));
    assert_eq!(
        rig.asked_over(HOUR).await,
        [0, 900, 1800, 2700],
        "that server may pass it on: asked, but sparingly"
    );
}

#[tokio::test]
async fn a_server_behind_nat_asks_at_once_and_then_no_more_than_the_authority_forgives() {
    // What a control plane before this one says of it, and what this one says.
    for addresses in [&["10.0.0.5"][..], &[]] {
        let rig = Rig::new(false, &[ELSEWHERE]);
        with_reachable(&rig.dir, addresses);
        let asked = rig.asked_over(HOUR).await;
        assert_eq!(
            asked,
            [0, 900, 1800, 2700],
            "{addresses:?}: DNS may name its public address or an old host's"
        );
    }
}

#[tokio::test]
async fn a_starting_spread_gets_its_certificate_while_dns_names_only_its_home() {
    let rig = Rig::new(true, &[OTHER]);
    rig.told(|table| {
        table["routes"][0]["spread_from"] = json!("srv_home");
        table["routes"][0]["servers"] = json!([{"id": "srv_home", "address": OTHER, "runs": ["rev_1"]}]);
    });
    rig.state.issue_certificates().await;
    assert_eq!(rig.authority.asked(), 1, "its home tries a challenge on its spreads (decision 0178)");
}

#[tokio::test]
async fn a_server_beside_the_edge_gets_and_renews_certificates_for_names_that_lead_to_the_edge() {
    let rig = Rig::new(true, &[OTHER]);
    // Its own address, and the team's edge address, where every public name of the team's leads (decision 0086).
    rig.told(|table| table["addresses"] = json!([HERE, OTHER]));
    rig.authority.ca.valid_until(rig.clock.now().plus(DAY * 90));
    rig.state.issue_certificates().await;
    assert_eq!(rig.authority.asked(), 1, "the edge passes its connections on here");
    rig.clock.advance(DAY * 70);
    rig.state.issue_certificates().await;
    assert_eq!(rig.authority.asked(), 2, "and the renewal's");
}

#[tokio::test]
async fn a_server_of_another_apps_spread_is_not_here_for_this_one() {
    let rig = Rig::new(true, &[OTHER]);
    rig.told(|table| {
        table["routes"][1]["servers"] = json!([{"id": "srv_home", "address": OTHER, "runs": ["rev_1"]}]);
    });
    rig.state.issue_certificates().await;
    assert_eq!(rig.authority.asked(), 0, "that server passes on nothing for {HOST}");
}

#[tokio::test]
async fn a_name_behind_cloudflare_or_a_named_proxy_is_asked_for_at_once_on_a_server_new_to_it() {
    let rig = Rig::new(false, &[CLOUDFLARE]);
    let asked = rig.asked_over(HOUR).await;
    assert_eq!(
        asked,
        [0, 900, 1800, 2700],
        "Cloudflare says nothing of where it leads: asked, but sparingly"
    );
    // An operator who named the proxies in front of this server said DNS names them.
    let dir = site();
    with_reachable(&dir, &["95.217.0.50"]);
    let (authority, clock) = (SwitchableCa::new(true), Arc::new(ManualClock::at(0)));
    let certificates = super::Certificates::load(dir.path().join("certs"), Arc::clone(&authority))
        .with_dns(SwitchableDns::pointing_at(&[ELSEWHERE]));
    let state = RouterState::new(dir.path())
        .with_clock(clock)
        .with_tls(Arc::new(certificates))
        .with_trusted_proxies(vec![weft_domain::IpNet::parse("93.184.216.34/32").unwrap()]);
    state.issue_certificates().await;
    assert_eq!(authority.asked(), 1);
}

#[tokio::test]
async fn a_name_this_servers_own_hosts_file_answers_for_is_asked_for_at_once() {
    let rig = Rig::new(true, &[IpAddr::from([127, 0, 1, 1])]);
    rig.state.issue_certificates().await;
    assert_eq!(rig.authority.asked(), 1, "what this server alone reads says nothing of what the world does");
}

#[tokio::test]
async fn an_aaaa_record_this_server_does_not_know_spends_no_more_than_the_authority_forgives() {
    let v6: IpAddr = "2a01:4f9::7".parse().unwrap();
    let rig = Rig::new(false, &[HERE, v6]);
    let asked = rig.asked_over(HOUR).await;
    assert_eq!(asked, [0, 900, 1800, 2700], "the authority asks at the AAAA record first, wherever it leads");
}

#[tokio::test]
async fn an_expired_certificate_is_not_active() {
    let rig = Rig::new(true, &[]);
    rig.with_a_certificate(PASS).await;
    assert_eq!(rig.status().unwrap().state, "active");
    rig.state.issue_certificates().await;
    rig.clock.advance(PASS);
    let status = rig.status().unwrap();
    assert_eq!(status.state, "refused", "it ran out this very moment: {status:?}");
    assert!(status.detail.is_some(), "{status:?}");
}

#[tokio::test]
async fn a_refused_renewal_is_said_beside_the_active_certificate() {
    let rig = Rig::new(true, &[]);
    rig.with_a_certificate(DAY * 20).await;
    assert_eq!(rig.status().unwrap().detail, None);
    rig.state.issue_certificates().await;
    let status = rig.status().unwrap();
    assert_eq!((status.state.as_str(), status.failures), ("active", Some(1)), "{status:?}");
    assert_eq!(status.not_after, Some((DAY * 90).as_millis().try_into().unwrap()));
    assert_eq!(status.retry_at, Some(rig.clock.now().plus(Duration::from_secs(30)).as_millis()));
    assert!(
        status.detail.as_deref().is_some_and(|why| why.contains("its DNS points elsewhere")),
        "{status:?}"
    );
}

/// Publishes nothing: an authority that refuses every wildcard asks for nothing to be proved.
pub(super) struct NoDns01;

impl Dns01 for NoDns01 {
    fn publish<'a>(&'a self, _: &'a str, _: &'a str) -> weft_ports::Publishing<'a, Result<(), CertError>> {
        Box::pin(async { Ok(()) })
    }

    fn take_back<'a>(&'a self, _: &'a str, _: &'a str) -> weft_ports::Publishing<'a, ()> {
        Box::pin(async {})
    }
}

/// Keeps a certificate for `host` under `dir`, as a router before this one left it, with `left` to run.
async fn left_on_disk(dir: &TempDir, file: &str, host: &str, left: Duration) {
    let ca = weft_adapter_fakes::TestCa::new().unwrap();
    let certificates =
        super::Certificates::load(dir.path().join("none"), weft_adapter_fakes::TestCa::new().unwrap());
    let made = ca.issue(host, &certificates).await.unwrap();
    let kept = json!({"chain_pem": made.chain_pem, "key_pem": made.key_pem, "not_after": u64::try_from(left.as_millis()).unwrap()});
    std::fs::create_dir_all(dir.path().join("certs")).unwrap();
    std::fs::write(dir.path().join("certs").join(file), kept.to_string()).unwrap();
}

#[tokio::test]
async fn a_wildcard_about_to_run_out_does_not_clear_its_hosts_refusals() {
    let dir = TempDir::new("router-old-wildcard");
    left_on_disk(&dir, "_.preview.example.com.json", "*.preview.example.com", DAY * 10).await;
    let (authority, clock) = (SwitchableCa::new(false), Arc::new(ManualClock::at(0)));
    let certificates = super::Certificates::load(dir.path().join("certs"), Arc::clone(&authority))
        .with_dns(SwitchableDns::pointing_at(&[HERE]));
    certificates.set_reachable([HERE]);
    let hosts = ["cart--shop.preview.example.com".to_owned()];
    for _ in 0..360 {
        let previews = Some(("preview.example.com", &NoDns01 as &dyn Dns01));
        certificates.issue_for(&hosts, previews, clock.as_ref()).await;
        clock.advance(PASS);
    }
    // At 0, 30, 90, 210, 510 and 1410 seconds, as any refused host.
    assert_eq!(
        authority.asked(),
        6,
        "a wildcard too old to cover a host does not make its refusals forgotten"
    );
}

#[tokio::test]
async fn a_certificate_that_cannot_be_kept_is_served_and_not_asked_for_again_at_once() {
    let rig = Rig::new(true, &[HERE]);
    // A file where the folder of certificates goes: nothing can be written there, as on a full disk.
    let certs = rig.dir.path().join("certs");
    std::fs::write(&certs, "").unwrap();
    assert_eq!(rig.asked_over(HOUR).await, [0], "issued once, and served from memory");
    assert!(rig.state.certificates.as_ref().unwrap().has(HOST));
    let status = rig.status().unwrap();
    assert_eq!(status.state, "active");
    assert!(status.detail.as_deref().is_some_and(|why| why.contains("cannot keep")), "{status:?}");
    // Once there is room again it is kept, with no new order.
    std::fs::remove_file(&certs).unwrap();
    assert_eq!(rig.asked_over(HOUR + PASS).await, [] as [u64; 0]);
    assert!(certs.join("shop.example.com.json").exists());
    assert_eq!(rig.status().unwrap().detail, None);
}

/// Issues what no server can serve.
struct Unreadable;

impl CertificateAuthority for Unreadable {
    async fn issue(&self, _: &str, _: &dyn Http01) -> Result<IssuedCertificate, CertError> {
        let until = weft_domain::Timestamp::from_millis(u64::MAX);
        Ok(IssuedCertificate { chain_pem: "none".to_owned(), key_pem: "none".to_owned(), not_after: until })
    }

    async fn issue_wildcard(&self, domain: &str, _: &dyn Dns01) -> Result<IssuedCertificate, CertError> {
        Err(CertError::Refused { host: domain.to_owned(), detail: "unread".to_owned() })
    }
}

#[tokio::test]
async fn a_certificate_this_server_cannot_serve_counts_as_a_refusal() {
    let dir = site();
    let clock = Arc::new(ManualClock::at(0));
    let state = with_dns(&dir, Unreadable, SwitchableDns::pointing_at(&[HERE]), &clock);
    for failures in 1..=2 {
        state.issue_certificates().await;
        let said =
            state.certificates.as_ref().unwrap().status(&[HOST.to_owned()], clock.now()).pop().unwrap();
        assert_eq!((said.state.as_str(), said.failures), ("refused", Some(failures)), "{said:?}");
        clock.advance(Duration::from_secs(30));
    }
}

/// Never answers for `HOST`, and says every other name is here.
struct Silent;

impl super::HostDns for Silent {
    fn lookup<'a>(&'a self, host: &'a str) -> Pin<Box<dyn Future<Output = Vec<IpAddr>> + Send + 'a>> {
        Box::pin(async move {
            if host == HOST {
                std::future::pending::<()>().await;
            }
            vec![HERE]
        })
    }
}

/// On the clock of the test, which moves on only while nothing else runs: a busy machine uses up none of the second.
#[tokio::test(start_paused = true)]
async fn a_name_whose_lookup_never_ends_does_not_hold_up_the_others() {
    let dir = TempDir::new("router-silent-dns");
    let authority = SwitchableCa::new(true);
    let certificates = super::Certificates::load(dir.path().join("certs"), Arc::clone(&authority))
        .with_dns(Silent)
        .with_lookup_limit(Duration::from_millis(20));
    let hosts = [HOST.to_owned(), "www.example.com".to_owned()];
    let clock = ManualClock::at(0);
    let pass = certificates.issue_for(&hosts, None, &clock);
    tokio::time::timeout(Duration::from_secs(1), pass).await.expect("the pass never ended");
    assert!(certificates.has("www.example.com"));
}

/// Takes ten minutes over every order, and refuses it.
struct Slow(Arc<ManualClock>);

impl CertificateAuthority for Slow {
    async fn issue(&self, host: &str, _: &dyn Http01) -> Result<IssuedCertificate, CertError> {
        self.0.advance(Duration::from_secs(600));
        Err(CertError::Refused { host: host.to_owned(), detail: "slowly".to_owned() })
    }

    async fn issue_wildcard(&self, domain: &str, _: &dyn Dns01) -> Result<IssuedCertificate, CertError> {
        Err(CertError::Refused { host: format!("*.{domain}"), detail: "slowly".to_owned() })
    }
}

#[tokio::test]
async fn a_wait_is_counted_from_when_its_host_was_refused_not_from_when_the_pass_began() {
    let dir = site();
    with_reachable(&dir, &["95.217.0.50"]);
    let clock = Arc::new(ManualClock::at(0));
    let state = with_dns(&dir, Slow(Arc::clone(&clock)), SwitchableDns::pointing_at(&[HERE]), &clock);
    state.issue_certificates().await;
    let status = state.certificates.as_ref().unwrap().status(&[HOST.to_owned()], clock.now()).pop().unwrap();
    assert_eq!(status.retry_at, Some((600 + 30) * 1000), "thirty seconds after the refusal: {status:?}");
}
