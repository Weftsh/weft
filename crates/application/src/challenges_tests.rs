use weft_adapter_fakes::{MemoryAbuse, MemoryDeployments, MemoryDns, MemoryProjects, MemoryServers};
use weft_domain::OurDomains;
use weft_testkit::block_on;

use super::*;
use crate::names::Names;

const NOW: Timestamp = Timestamp::from_millis(1_796_666_400_000);
const PREVIEWS: &str = "weft.page";
const AT: &str = "_acme-challenge.weft.page";
const OFFERED: Wildcard = Wildcard { publishes: true, open_sign_up: false, turned_off: false };

fn value(c: char) -> String {
    std::iter::repeat_n(c, 42).chain(std::iter::once('A')).collect()
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn ours() -> TeamId {
    TeamId::first()
}

fn requests(store: &MemoryServers, wildcard: Wildcard) -> ChallengeRequests<'_, MemoryServers> {
    ChallengeRequests { store, wildcard, previews: PREVIEWS }
}

fn pass(dns: &MemoryDns, store: &MemoryServers, now: Timestamp) -> Result<ChallengesPass, NamesError> {
    let published = block_on(dns.challenges()).unwrap();
    block_on(publish_challenges(dns, store, published, now))
}

/// Only a control plane that publishes DNS and is closed to sign-up, its operator not having turned it off, offers
/// the wildcard, and then only to the operator's own team (decision 0101).
#[test]
fn offers_the_wildcard_only_to_the_operators_team_on_a_closed_control_plane_that_publishes() {
    assert_eq!(OFFERED.offered_to(&ours(), PREVIEWS).as_deref(), Some("*.weft.page"));
    assert_eq!(OFFERED.offered_to(&TeamId::parse("team_other").unwrap(), PREVIEWS), None);
    for not in [
        Wildcard { publishes: false, ..OFFERED },
        Wildcard { open_sign_up: true, ..OFFERED },
        Wildcard { turned_off: true, ..OFFERED },
    ] {
        assert_eq!(not.offered_to(&ours(), PREVIEWS), None, "{not:?}");
    }
}

#[test]
fn keeps_a_servers_value_at_the_wildcards_name_for_ten_minutes() {
    let store = MemoryServers::default();
    let kept =
        block_on(requests(&store, OFFERED).keep(&ours(), &server("srv_a"), AT, &value('a'), NOW)).unwrap();
    assert_eq!(kept.until, NOW.plus(Duration::from_secs(600)));
    assert_eq!(block_on(store.live_challenges(NOW)).unwrap(), [kept]);
}

/// A security claim: another team's server, a name that is not the wildcard's, and a value that could carry anything
/// into a TXT record are each refused, and nothing is kept.
#[test]
fn refuses_another_teams_server_another_name_and_a_value_that_is_no_challenges() {
    let store = MemoryServers::default();
    let asks = requests(&store, OFFERED);
    let theirs = TeamId::parse("team_other").unwrap();
    let keep = |team: &TeamId, name: &str, value: &str| {
        block_on(asks.keep(team, &server("srv_a"), name, value, NOW)).unwrap_err()
    };
    assert_eq!(keep(&theirs, AT, &value('a')), ChallengeError::NotYours);
    let elsewhere = "_acme-challenge.shop.weft.app";
    assert_eq!(keep(&ours(), elsewhere, &value('a')), ChallengeError::Name(elsewhere.to_owned()));
    assert_eq!(keep(&ours(), AT, "\"v=spf1 include:evil\""), ChallengeError::Value);
    let closed = requests(&store, Wildcard { open_sign_up: true, ..OFFERED });
    let refused = block_on(closed.keep(&ours(), &server("srv_a"), AT, &value('a'), NOW)).unwrap_err();
    assert_eq!(refused, ChallengeError::NotOffered);
    assert!(block_on(store.live_challenges(NOW)).unwrap().is_empty());
}

/// A server takes back its own value, even once the wildcard is no longer offered, and never another server's.
#[test]
fn takes_back_a_servers_own_value_alone_whatever_is_offered_now() {
    let store = MemoryServers::default();
    for id in ["srv_a", "srv_b"] {
        block_on(requests(&store, OFFERED).keep(&ours(), &server(id), AT, &value('a'), NOW)).unwrap();
    }
    let off = requests(&store, Wildcard { turned_off: true, ..OFFERED });
    block_on(off.take_back(&server("srv_a"), AT, &value('a'))).unwrap();
    let left: Vec<ServerId> =
        block_on(store.live_challenges(NOW)).unwrap().into_iter().map(|c| c.server).collect();
    assert_eq!(left, [server("srv_b")]);
}

/// Two servers' values side by side, each published once; one taken back is taken down and the other stays; one
/// whose lease ran out (its router stopped) is taken down by the next pass.
#[test]
fn publishes_every_kept_value_and_takes_down_each_taken_back_or_run_out() {
    let (dns, store) = (MemoryDns::default(), MemoryServers::default());
    let asks = requests(&store, OFFERED);
    block_on(asks.keep(&ours(), &server("srv_a"), AT, &value('a'), NOW)).unwrap();
    block_on(asks.keep(&ours(), &server("srv_b"), AT, &value('b'), NOW)).unwrap();
    let first = pass(&dns, &store, NOW).unwrap();
    assert_eq!(first.changed.iter().filter(|c| c.adds).count(), 2);
    assert_eq!(dns.challenge_values(AT), [value('a'), value('b')]);
    assert_eq!(first.published, block_on(dns.challenges()).unwrap(), "the pass knows what it left published");
    assert!(pass(&dns, &store, NOW).unwrap().changed.is_empty(), "nothing to do twice");
    block_on(asks.take_back(&server("srv_a"), AT, &value('a'))).unwrap();
    pass(&dns, &store, NOW).unwrap();
    assert_eq!(dns.challenge_values(AT), [value('b')]);
    let run_out = pass(&dns, &store, NOW.plus(CHALLENGE_LEASE)).unwrap();
    assert_eq!(run_out.changed, [ChallengeChange { name: AT.to_owned(), value: value('b'), adds: false }]);
    assert!(dns.challenge_values(AT).is_empty());
    assert!(run_out.published.is_empty());
}

/// A pass that read what was published before another control plane published a second server's value, and the
/// store once the first server took its value back, takes down the first value alone: the second stays published
/// while its authority checks it (`specs/tla/DnsChallenges.tla`).
#[test]
fn a_pass_that_read_what_was_published_before_another_plane_changed_it_leaves_every_kept_value() {
    let (dns, store) = (MemoryDns::default(), MemoryServers::default());
    let asks = requests(&store, OFFERED);
    block_on(asks.keep(&ours(), &server("srv_a"), AT, &value('a'), NOW)).unwrap();
    pass(&dns, &store, NOW).unwrap();
    let stale = block_on(dns.challenges()).unwrap();
    block_on(asks.keep(&ours(), &server("srv_b"), AT, &value('b'), NOW)).unwrap();
    pass(&dns, &store, NOW).unwrap();
    block_on(asks.take_back(&server("srv_a"), AT, &value('a'))).unwrap();
    block_on(publish_challenges(&dns, &store, stale, NOW)).unwrap();
    assert_eq!(dns.challenge_values(AT), [value('b')]);
}

/// A value the publisher refuses holds back no other and is tried again; one that cannot be reached ends the pass.
#[test]
fn a_refused_value_holds_back_no_other_and_a_publisher_that_is_down_ends_the_pass() {
    let (dns, store) = (MemoryDns::default(), MemoryServers::default());
    let elsewhere = "_acme-challenge.weft.example";
    block_on(store.store_challenge(
        StoredChallenge {
            server: server("srv_a"),
            name: elsewhere.to_owned(),
            value: value('a'),
            until: NOW.plus(CHALLENGE_LEASE),
        },
        NOW,
    ))
    .unwrap();
    block_on(requests(&store, OFFERED).keep(&ours(), &server("srv_a"), AT, &value('b'), NOW)).unwrap();
    dns.refuse(elsewhere);
    let done = pass(&dns, &store, NOW).unwrap();
    assert_eq!(done.refused.len(), 1);
    assert_eq!(dns.challenge_values(AT), [value('b')]);
    dns.fail(true);
    block_on(requests(&store, OFFERED).keep(&ours(), &server("srv_b"), AT, &value('c'), NOW)).unwrap();
    assert!(matches!(
        block_on(publish_challenges(&dns, &store, Challenges::new(), NOW)),
        Err(NamesError::Dns(_))
    ));
}

/// A names pass publishes the challenges too, and says what it left published.
#[test]
fn a_names_pass_publishes_the_challenges_servers_keep() {
    let (dns, store) = (MemoryDns::default(), MemoryServers::default());
    let (projects, deployments, abuse) =
        (MemoryProjects::default(), MemoryDeployments::default(), MemoryAbuse::default());
    block_on(requests(&store, OFFERED).keep(&ours(), &server("srv_a"), AT, &value('a'), NOW)).unwrap();
    let names = Names {
        projects: &projects,
        deployments: &deployments,
        servers: &store,
        dns: &dns,
        abuse: &abuse,
        domains: OurDomains { platform: "weft.app", previews: PREVIEWS },
        private: false,
    };
    let done = block_on(names.reconcile(NOW)).unwrap();
    assert_eq!(done.challenges.published.get(AT).map(|v| v.len()), Some(1));
    assert_eq!(dns.challenge_values(AT), [value('a')]);
}
