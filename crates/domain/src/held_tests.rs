use std::time::Duration;

use proptest::prelude::*;

use super::*;
use crate::ids::{ServerId, TeamId};
use crate::server::{AgentReport, OFFLINE_AFTER};

const EDGE: &str = "198.51.100.1";
const LIAR: &str = "198.51.100.9";

fn at(seconds: u64) -> Timestamp {
    Timestamp::from_millis(seconds * 1_000)
}

/// `record` as its agent's call at `now` leaves it, saying `address` and `key`, as the store keeps it.
fn calls(record: &mut ServerRecord, address: Option<&str>, key: Option<&str>, now: Timestamp) {
    let (address, key) = (address.map(|a| a.parse().unwrap()), key.map(str::to_owned));
    record.held = Held::after(record, address, key.as_ref(), now);
    (record.address, record.router_key, record.last_seen) = (address, key, now);
}

/// A server whose agent first calls at `now`, saying `address` and `key`.
fn server(id: &str, address: &str, key: &str, now: Timestamp) -> ServerRecord {
    let report = AgentReport {
        address: Some(address.parse().unwrap()),
        router_key: Some(key.to_owned()),
        ..AgentReport::new("0.3.0", None)
    };
    ServerRecord::new(ServerId::parse(id).unwrap(), TeamId::first(), &report, now)
}

fn at_edge(among: &[ServerRecord], now: Timestamp) -> &str {
    holder_of_address(EDGE.parse().unwrap(), among, now).unwrap().id.as_str()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Whatever one server says of itself, however often and however long it has been the team's, another that calls in
    /// keeps the address and the key it said first.
    #[test]
    fn no_word_of_one_server_moves_anothers_address_or_key(
        words in proptest::collection::vec((0..4_usize, 0..4_usize, 1..30_u64), 1..12),
    ) {
        let mut liar = server("srv_a_liar", LIAR, "key_liar", at(0));
        let mut edge = server("srv_edge", EDGE, "key_edge", at(100));
        let mut now = 100;
        for (address, key, later) in words {
            now += later;
            calls(&mut edge, Some(EDGE), Some("key_edge"), at(now));
            let address = [None, Some(LIAR), Some(EDGE), Some("::ffff:198.51.100.1")][address];
            calls(&mut liar, address, [None, Some("key_liar"), Some("key_edge"), Some("key_new")][key], at(now + 1));
            let team = [liar.clone(), edge.clone()];
            prop_assert_eq!(at_edge(&team, at(now + 1)), "srv_edge");
            prop_assert_eq!(edge.own_address(&team, at(now + 1)), Some(EDGE.parse().unwrap()));
            prop_assert_eq!(edge.own_router_key(&team, at(now + 1)), Some("key_edge"));
            prop_assert!(liar.own_router_key(&team, at(now + 1)) != Some("key_edge"));
        }
    }
}

#[test]
fn an_address_goes_to_the_next_server_that_says_it_once_the_one_there_is_quiet_or_removed() {
    let edge = server("srv_old", EDGE, "key_old", at(0));
    let next = server("srv_new", EDGE, "key_new", at(30));
    let team = [edge.clone(), next.clone()];
    assert_eq!(at_edge(&team, at(30)), "srv_old");
    let quiet = Timestamp::from_millis(0).plus(OFFLINE_AFTER);
    assert_eq!(at_edge(&team, quiet), "srv_new", "a cloud gave a destroyed server's address to the next");
    let removed = ServerRecord { standing: Standing::Retired, ..edge };
    let team = [removed.clone(), next];
    assert_eq!(at_edge(&team, at(30)), "srv_new", "at once when it was removed from the team");
    assert_eq!(removed.own_router_key(&team, at(30)), None);
}

#[test]
fn a_call_that_does_not_say_where_a_server_is_gives_its_place_to_nobody() {
    let mut edge = server("srv_edge", EDGE, "key_edge", at(0));
    let liar = server("srv_a_liar", EDGE, "key_liar", at(10));
    calls(&mut edge, None, None, at(20));
    calls(&mut edge, Some(EDGE), Some("key_edge"), at(30));
    assert_eq!(at_edge(&[liar, edge], at(30)), "srv_edge", "it said so before the other did");
}

/// Rows an older release wrote beside this one: it changes what a server says and not what is held.
#[test]
fn judges_a_record_an_older_release_wrote_by_the_calls_it_does_know_of() {
    let mut before = server("srv_edge", EDGE, "key_edge", at(0));
    before.held = Held::default();
    let mut moved = server("srv_a_liar", LIAR, "key_liar", at(0));
    (moved.address, moved.last_seen) = (Some(EDGE.parse().unwrap()), at(40));
    assert_eq!(at_edge(&[moved.clone(), before.clone()], at(41)), "srv_edge");
    calls(&mut before, Some(EDGE), Some("key_edge"), at(50));
    assert_eq!(
        before.held.address,
        Some((EDGE.parse().unwrap(), at(0))),
        "since the last call it heard, as far as is known"
    );
    calls(&mut moved, Some(EDGE), Some("key_liar"), at(50));
    assert_eq!(moved.held.address.as_ref().map(|(_, since)| *since), Some(at(50)));
    // A server connected long ago, taken over, says the edge's address to the older one: as new as that call.
    let mut edge = server("srv_edge", EDGE, "key_edge", at(20));
    let mut liar = server("srv_a_liar", EDGE, "key_liar", at(0));
    (liar.held, liar.last_seen) = (Held::default(), at(40));
    assert_eq!(at_edge(&[liar.clone(), edge.clone()], at(41)), "srv_edge");
    calls(&mut edge, Some(EDGE), Some("key_edge"), at(45));
    calls(&mut liar, Some(EDGE), Some("key_liar"), at(45));
    assert_eq!(at_edge(&[liar, edge], at(46)), "srv_edge", "nor once it calls this one");
}
