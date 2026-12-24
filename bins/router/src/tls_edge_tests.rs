//! A name at the team's edge address that was refused is asked for again once the address is at another server (decision
//! 0210, `specs/tla/EdgeCertificates.tla`), never a fifth time in an hour, and every other name waits as it did.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::json;
use weft_ports::{CertError, CertificateAuthority, Clock, Dns01, Http01, IssuedCertificate};

use super::dns_tests::{SwitchableCa, with_dns};
use super::gate_tests::{CLOUDFLARE, DAY, HERE, HOST, HOUR, NoDns01, OTHER as EDGE, PASS, Rig};
use crate::RouterState;

const MINUTE: Duration = Duration::from_secs(60);

impl Rig {
    /// A router whose host DNS has at `dns`, of a team whose edge address is `EDGE`, at the server that stopped.
    fn after_a_failover(allow: bool, dns: std::net::IpAddr) -> Self {
        let rig = Self::new(allow, &[dns]);
        rig.told(|table| table["addresses"] = json!([HERE, EDGE]));
        rig.edge_at(Some("srv_stopped"));
        rig
    }

    /// The control plane says which server the edge address is at; none, while it is being moved.
    fn edge_at(&self, server: Option<&str>) {
        self.told(|table| table["edge_at"] = json!({"address": EDGE, "server": server}));
    }

    fn retry_at(&self) -> Option<u64> {
        self.status().unwrap().retry_at
    }
}

#[tokio::test]
async fn a_refused_app_is_asked_for_at_the_first_look_after_the_edge_address_moved() {
    // To this server, and to a third, which passes the authority's challenge on here.
    for server in ["srv_here", "srv_third"] {
        let rig = Rig::after_a_failover(false, EDGE);
        assert_eq!(rig.asked_over(PASS).await, [0], "refused: the address leads to a server that stopped");
        rig.edge_at(None);
        assert_eq!(rig.asked_over(PASS).await, [] as [u64; 0], "it is being moved");
        rig.edge_at(Some(server));
        rig.authority.allow.store(true, Ordering::SeqCst);
        assert_eq!(rig.asked_over(PASS).await, [0], "the address is at {server} now");
        assert!(rig.state.certificates.as_ref().unwrap().has(HOST));
    }
}

/// Refuses every order, and has the edge address at `srv_here` before it says so.
struct MovesMeanwhile {
    authority: Arc<SwitchableCa>,
    routes: std::path::PathBuf,
}

impl CertificateAuthority for MovesMeanwhile {
    async fn issue(&self, host: &str, http01: &dyn Http01) -> Result<IssuedCertificate, CertError> {
        let mut table: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&self.routes).unwrap()).unwrap();
        table["edge_at"] = json!({"address": EDGE, "server": "srv_here"});
        std::fs::write(&self.routes, table.to_string()).unwrap();
        self.authority.issue(host, http01).await
    }

    async fn issue_wildcard(&self, domain: &str, dns01: &dyn Dns01) -> Result<IssuedCertificate, CertError> {
        self.authority.issue_wildcard(domain, dns01).await
    }
}

#[tokio::test]
async fn an_order_under_way_as_the_address_moved_is_made_again_at_the_next_look() {
    let mut rig = Rig::after_a_failover(false, EDGE);
    let (authority, routes) = (Arc::clone(&rig.authority), rig.dir.path().join("routes.json"));
    let moves = MovesMeanwhile { authority, routes };
    rig.state = with_dns(&rig.dir, moves, Arc::clone(&rig.dns), &rig.clock);
    assert_eq!(rig.asked_over(MINUTE).await, [0, 10], "the first was refused at the server that stopped");
}

#[tokio::test]
async fn an_address_that_moves_gets_a_refused_name_four_orders_an_hour_and_no_fifth() {
    let rig = Rig::after_a_failover(false, EDGE);
    assert_eq!(rig.asked_over(MINUTE + PASS * 3).await, [0, 60]);
    assert_eq!(rig.retry_at(), Some((60 + 1200) * 1000));
    rig.edge_at(Some("srv_here"));
    // Counted from the first order: at 1½ and 21½ minutes, then an hour after the first of the four.
    assert_eq!(rig.asked_over(MINUTE * 25).await, [0, 1200]);
    assert_eq!(
        rig.retry_at(),
        Some(3_600_000),
        "diagnose says when it is next asked for, the hour counted in"
    );
    let begun = rig.clock.now().since(weft_domain::Timestamp::from_millis(0)).as_secs();
    assert_eq!(rig.asked_over(HOUR).await.first(), Some(&(3600 - begun)));
}

#[tokio::test]
async fn an_address_that_never_rests_gets_no_name_a_fifth_order_in_any_hour() {
    let rig = Rig::after_a_failover(false, EDGE);
    let mut asked = Vec::new();
    for moves in 0..24_u64 {
        rig.edge_at(Some(if moves % 2 == 0 { "srv_stopped" } else { "srv_stops_too" }));
        asked.extend(rig.asked_over(MINUTE * 5).await.into_iter().map(|at| moves * 300 + at));
    }
    assert!(asked.len() >= 8, "it is asked for all the same: {asked:?}");
    for five in asked.windows(5) {
        assert!(five[4] - five[0] >= 3600, "five orders within an hour: {five:?} of {asked:?}");
    }
}

#[tokio::test]
async fn a_table_that_names_no_server_ends_no_wait() {
    let rig = Rig::after_a_failover(false, EDGE);
    assert_eq!(rig.asked_over(MINUTE + PASS).await, [0, 60]);
    rig.edge_at(None);
    assert_eq!(rig.asked_over(MINUTE * 19).await, [] as [u64; 0]);
    rig.edge_at(Some("srv_stopped"));
    assert_eq!(rig.asked_over(MINUTE).await, [50], "nor does one that names the same server again");
}

#[tokio::test]
async fn a_domain_behind_cloudflare_is_asked_for_again_too() {
    for told_of_cloudflare in [true, false] {
        let rig = Rig::after_a_failover(false, CLOUDFLARE);
        if told_of_cloudflare {
            rig.state.certificates.as_ref().unwrap().set_cloudflare([HOST]);
        }
        assert_eq!(rig.asked_over(MINUTE * 2).await, [0, 60]);
        rig.edge_at(Some("srv_here"));
        assert_eq!(rig.asked_over(MINUTE * 21).await, [0, 1200], "only Cloudflare knows where it leads on");
    }
}

#[tokio::test]
async fn a_router_that_asks_for_any_name_counts_each_as_at_the_edge_address() {
    let mut rig = Rig::after_a_failover(false, EDGE);
    let certificates = super::Certificates::load(rig.dir.path().join("certs"), Arc::clone(&rig.authority))
        .asking_for_any_name();
    let state = RouterState::new(rig.dir.path()).with_clock(Arc::clone(&rig.clock));
    rig.state = Arc::new(state.with_tls(Arc::new(certificates)));
    let hosts = rig.asked_over(PASS * 2).await.len();
    rig.edge_at(Some("srv_here"));
    assert_eq!(rig.asked_over(PASS * 2).await, vec![0; hosts]);
    assert_eq!(rig.dns.asked(), 0, "it looks none of them up");
}

#[tokio::test]
async fn a_name_not_at_the_edge_address_and_a_table_that_does_not_say_wait_as_before() {
    let rig = Rig::after_a_failover(false, HERE);
    let mut asked = rig.asked_over(PASS).await;
    for (n, server) in ["srv_here", "srv_third"].into_iter().cycle().take(29).enumerate() {
        rig.edge_at(Some(server));
        asked.extend(rig.asked_over(PASS).await.into_iter().map(|at| (n as u64 + 1) * 10 + at));
    }
    assert_eq!(asked, [0, 30, 90, 210], "at this server's own address, in the same table");
    let rig = Rig::after_a_failover(false, EDGE);
    rig.told(|table| drop(table.as_object_mut().unwrap().remove("edge_at")));
    assert_eq!(rig.asked_over(MINUTE * 5).await, [0, 30, 90, 210], "a control plane from before the word");
}

#[tokio::test]
async fn a_certificate_in_force_is_renewed_as_before_wherever_the_edge_address_is() {
    let rig = Rig::after_a_failover(true, EDGE);
    rig.with_a_certificate(DAY * 20).await;
    rig.dns.set_addresses(&[EDGE]);
    let mut asked = rig.asked_over(PASS).await;
    for n in 1..30 {
        rig.edge_at(Some(if n % 2 == 0 { "srv_here" } else { "srv_third" }));
        asked.extend(rig.asked_over(PASS).await.into_iter().map(|at| n * 10 + at));
    }
    assert_eq!(asked, [0, 30, 90, 210]);
}

#[tokio::test]
async fn a_name_that_leaves_the_edge_address_waits_as_any_other_again() {
    let rig = Rig::after_a_failover(false, EDGE);
    assert_eq!(rig.asked_over(MINUTE + PASS).await, [0, 60]);
    // Edge mode is turned off: its names point at their servers again.
    rig.told(|table| drop(table.as_object_mut().unwrap().remove("edge_at")));
    rig.dns.set_addresses(&[HERE]);
    assert_eq!(rig.asked_over(MINUTE).await, [50], "a minute after its second refusal, and not twenty");
}

#[tokio::test]
async fn a_refused_wildcard_waits_as_before_wherever_the_edge_address_is() {
    let rig = Rig::after_a_failover(false, EDGE);
    let certificates = rig.state.certificates.as_ref().unwrap();
    let mut refused = Vec::new();
    for pass in 0..12_u64 {
        let server = Some(if pass % 2 == 0 { "srv_here" } else { "srv_third" }.to_owned());
        certificates.set_edge_at(Some(weft_contracts::EdgeAt { address: EDGE, server }));
        let previews = Some(("preview.example.com", &NoDns01 as &dyn Dns01));
        let problems = certificates.issue_for(&[], previews, rig.clock.as_ref()).await;
        refused.extend((!problems.is_empty()).then_some(pass * 10));
        rig.clock.advance(PASS);
    }
    assert_eq!(refused, [0, 30, 90], "it is proved by DNS, and not through the address");
}
