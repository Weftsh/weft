//! A name Weft has published itself is asked for by the routing table's word (decision 0210,
//! `specs/tla/CertificateOrders.tla`), whatever this server's own resolver still remembers: at once where it leads
//! here, held where it leads to another server, and never a fifth time in an hour.

use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::json;

use super::gate_tests::{DAY, HERE, HOST, HOUR, OTHER, PASS, Rig};

const MINUTE: Duration = Duration::from_secs(60);
/// From the word to the order at most: a pass every 10 seconds, and a rest of 20.
const SOON: Duration = Duration::from_secs(30);
const NEVER: [u64; 0] = [];

impl Rig {
    /// The control plane says Weft has published `HOST` at `addresses`.
    fn published_at(&self, addresses: &[std::net::IpAddr]) {
        self.told(|table| {
            let routes = table["routes"].as_array_mut().unwrap();
            let route = routes.iter_mut().find(|route| route["host"] == HOST).unwrap();
            route["published"] = json!(addresses);
        });
    }

    fn has_a_certificate(&self) -> bool {
        self.state.certificates.as_ref().unwrap().has(HOST)
    }
}

#[tokio::test]
async fn a_name_published_here_is_asked_for_at_the_first_look_though_no_lookup_finds_it() {
    let rig = Rig::new(true, &[]);
    rig.published_at(&[HERE]);
    assert_eq!(rig.asked_over(PASS).await, [0]);
    assert!(rig.has_a_certificate());
    assert_eq!(rig.dns.asked(), 0, "nor is it looked up");
}

#[tokio::test]
async fn a_name_held_as_found_nowhere_gets_its_certificate_soon_after_the_word() {
    // Whenever the word comes between two looks at DNS.
    for held in 1..=6 {
        let rig = Rig::new(true, &[]);
        assert_eq!(rig.asked_over(PASS * held).await, NEVER, "no word yet, and DNS has none");
        rig.published_at(&[HERE]);
        assert_eq!(rig.asked_over(SOON).await.len(), 1, "after {held} passes");
        assert!(rig.has_a_certificate());
    }
}

#[tokio::test]
async fn a_name_the_authority_refuses_every_time_is_asked_for_four_times_an_hour_at_most() {
    let rig = Rig::new(false, &[]);
    rig.published_at(&[HERE]);
    let minutes = [0, 1, 21, 41, 61].map(|minute| minute * 60);
    assert_eq!(rig.asked_over(MINUTE * 62).await, minutes);
}

#[tokio::test]
async fn an_hourly_order_made_just_before_the_word_is_the_first_of_the_row() {
    let rig = Rig::new(false, &[]);
    assert_eq!(rig.asked_over(HOUR + PASS).await, [3600], "held for an hour, and refused");
    rig.published_at(&[HERE]);
    // Counted from ten seconds after that order: 1, 21, 41 and 61 minutes after it.
    assert_eq!(rig.asked_over(MINUTE * 62).await, [50, 1250, 2450, 3650]);
}

#[tokio::test]
async fn a_name_published_at_another_server_is_held_until_the_word_names_this_one() {
    let rig = Rig::new(true, &[]);
    rig.published_at(&[OTHER]);
    assert_eq!(rig.asked_over(MINUTE * 5).await, NEVER);
    let status = rig.status().unwrap();
    let detail = status.detail.unwrap();
    assert_eq!(status.state, "waiting_dns");
    assert!(!detail.contains("to resolve"), "nobody looked it up: {detail}");
    assert!(detail.contains("Weft has published it at 95.217.0.51; expected 95.217.0.50"), "{detail}");
    assert_eq!((status.observed, status.expected), (vec![OTHER.to_string()], vec![HERE.to_string()]));
    rig.published_at(&[HERE]);
    assert_eq!(rig.asked_over(SOON).await.len(), 1);
    assert!(rig.has_a_certificate());
    // Never told of this one, it is asked for once an hour, as any name that leads elsewhere.
    let rig = Rig::new(false, &[]);
    rig.published_at(&[OTHER]);
    assert_eq!(rig.asked_over(HOUR * 2 + PASS).await, [3600, 7200]);
}

#[tokio::test]
async fn a_refused_name_says_what_the_authority_answered_and_not_that_it_waits_for_dns() {
    let rig = Rig::new(false, &[]);
    rig.published_at(&[HERE]);
    rig.asked_over(PASS).await;
    let status = rig.status().unwrap();
    assert_eq!((status.state.as_str(), status.failures), ("refused", Some(1)));
    assert_eq!(status.retry_at, Some(60_000));
    assert!(status.detail.is_some_and(|why| why.contains("its DNS points elsewhere")));
}

#[tokio::test]
async fn a_server_that_cannot_tell_its_own_address_asks_at_once_too() {
    let rig = Rig::new(false, &[]);
    rig.told(|table| table["addresses"] = json!(["10.0.0.5"]));
    rig.published_at(&[HERE]);
    assert_eq!(rig.asked_over(MINUTE * 22).await, [0, 60, 1260]);
}

#[tokio::test]
async fn a_table_from_before_the_word_is_gone_by_as_before() {
    // A control plane that says nothing of where a name is published, and one that says it has published none.
    for says_nothing in [true, false] {
        let rig = Rig::new(false, &[]);
        if !says_nothing {
            rig.published_at(&[]);
        }
        assert_eq!(rig.asked_over(HOUR + PASS).await, [3600], "found nowhere: held");
        assert!(rig.dns.asked() > 100, "and looked up all the while");
        assert!(rig.status().unwrap().detail.unwrap().contains("waiting for DNS to resolve"));
        rig.dns.set_addresses(&[HERE]);
        assert_eq!(
            rig.asked_over(MINUTE * 4).await,
            [20, 80, 200],
            "found here: the ladder of decision 0018"
        );
    }
}

#[tokio::test]
async fn a_certificate_in_force_is_renewed_as_before_wherever_the_name_is_published() {
    for at in [HERE, OTHER] {
        let rig = Rig::new(true, &[]);
        rig.with_a_certificate(DAY * 20).await;
        rig.published_at(&[at]);
        rig.dns.set_addresses(&[]);
        assert_eq!(rig.asked_over(MINUTE * 4).await, [0, 30, 90, 210], "published at {at}");
    }
}

#[tokio::test]
async fn a_name_published_at_the_edge_address_is_asked_for_again_once_that_has_moved() {
    let rig = Rig::new(false, &[]);
    rig.published_at(&[OTHER]);
    rig.told(|table| table["edge_at"] = json!({"address": OTHER, "server": "srv_stopped"}));
    assert_eq!(rig.asked_over(PASS).await, [0], "the edge passes its connections on here");
    rig.told(|table| table["edge_at"] = json!({"address": OTHER, "server": "srv_here"}));
    rig.authority.allow.store(true, Ordering::SeqCst);
    assert_eq!(rig.asked_over(PASS).await, [0]);
    assert!(rig.has_a_certificate());
}
