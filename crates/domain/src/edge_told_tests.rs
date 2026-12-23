//! Who takes the address among servers of which some said that they have their part in the edge, and some did not (the
//! model's `Told`, `Taker` and `Keeps`).

use super::quiet::{ids, sorted};
use super::*;
use crate::edge_chosen::{choose, to_ask, told};

const SERVERS: [&str; 3] = ["srv_a", "srv_b", "srv_c"];

#[test]
fn a_server_is_told_while_what_its_agent_said_is_the_address_of_the_edge() {
    let says = |name, address: Option<&str>| ServerRecord {
        edge_address: address.map(|address| address.parse().unwrap()),
        ..server(name)
    };
    let edge = record(Some("srv_a"), None);
    let servers = [
        says("srv_a", Some("203.0.113.50")),
        says("srv_b", None),
        says("srv_c", Some("203.0.113.51")),
        ServerRecord { last_seen: Timestamp::from_millis(0), ..says("srv_d", Some("203.0.113.50")) },
    ];
    assert_eq!(told(&servers, edge.address), ids(&["srv_a", "srv_d"]), "one said it of an edge before this");
}

/// The pair chosen for the holder `srv_a` and the standby `srv_b`, one that is not there being "none".
fn from(fit: &[&str], answering: &[&str], told: &[&str], long_quiet: bool) -> [String; 2] {
    let (fit, answering, told) = (ids(fit), ids(answering), ids(told));
    let weighed = Weighed { fit: &fit, answering: &answering, told: &told, long_quiet };
    let (holder, standby) = choose(Some(&id("srv_a")), Some(&id("srv_b")), weighed);
    [holder, standby].map(|server| server.map_or_else(|| "none".to_owned(), |id| id.to_string()))
}

#[test]
fn an_address_that_must_move_goes_to_a_told_server_first() {
    let fit = ["srv_d", "srv_c", "srv_b"];
    assert_eq!(
        from(&fit, &[], &["srv_b", "srv_c"], false),
        ["srv_b", "srv_c"],
        "the standby, then a told one"
    );
    assert_eq!(from(&fit, &[], &["srv_c"], false), ["srv_c", "srv_b"], "a fit standby stays, told or not");
    assert_eq!(from(&["srv_d", "srv_c"], &[], &["srv_c"], false), ["srv_c", "srv_d"], "then the most memory");
    assert_eq!(from(&fit, &[], &[], false), ["srv_b", "srv_d"], "with none told, as before");
    let answering = ["srv_d", "srv_b", "srv_c"];
    assert_eq!(from(&[], &answering, &["srv_c"], false), ["srv_c", "none"], "with no agent calling too");
    assert_eq!(from(&[], &answering, &[], false), ["srv_b", "none"], "and with none told, as before");
    assert_eq!(
        from(&["srv_d"], &[], &["srv_c"], false),
        ["srv_d", "none"],
        "one that cannot take it counts not"
    );
}

#[test]
fn a_new_standby_is_a_told_server_first() {
    let fit = ["srv_d", "srv_c", "srv_a"];
    assert_eq!(from(&fit, &[], &["srv_a", "srv_c"], false), ["srv_a", "srv_c"]);
    assert_eq!(from(&fit, &[], &["srv_a"], false), ["srv_a", "srv_d"]);
}

#[test]
fn a_holder_keeps_the_address_whether_or_not_it_said_that_it_has_its_part() {
    assert_eq!(from(&["srv_c", "srv_b", "srv_a"], &[], &["srv_b", "srv_c"], false), ["srv_a", "srv_b"]);
    assert_eq!(
        from(&["srv_b"], &["srv_a"], &["srv_b"], false),
        ["srv_a", "srv_b"],
        "it is quiet and answers"
    );
}

#[test]
fn a_holder_quiet_for_too_long_gives_the_address_to_a_told_server_alone() {
    let keeps = ["srv_a", "srv_b"];
    assert_eq!(from(&["srv_c", "srv_b"], &["srv_a"], &[], true), keeps, "as with agents that all are older");
    assert_eq!(from(&["srv_c", "srv_b"], &["srv_a"], &["srv_a"], true), keeps);
    assert_eq!(from(&["srv_c", "srv_b"], &["srv_a"], &["srv_c"], true), ["srv_c", "srv_b"]);
    assert_eq!(from(&["srv_c", "srv_b"], &[], &[], true), ["srv_b", "srv_c"], "its router does not answer");
    let answering = ["srv_c", "srv_b", "srv_a"];
    assert_eq!(from(&[], &answering, &["srv_c"], true), ["srv_c", "none"], "with no agent calling too");
    assert_eq!(
        from(&[], &answering, &["srv_a", "srv_c"], true),
        ["srv_a", "none"],
        "but it has its part itself"
    );
    assert_eq!(from(&[], &answering, &[], true), ["srv_a", "none"]);
}

#[test]
fn asks_a_holder_quiet_for_too_long_while_no_fit_server_is_told() {
    let quiet = sorted(&["srv_c", "srv_b"], &["srv_a"]);
    let ask = |told: &[&str]| to_ask(Some(&id("srv_a")), true, &quiet, &ids(told));
    assert_eq!(ask(&[]), ids(&["srv_a"]));
    assert_eq!(ask(&["srv_a"]), ids(&["srv_a"]));
    assert_eq!(ask(&["srv_b"]), [], "it is replaced whatever it answers");
}

/// The model's `ToldFirst`, `QuietKeeps` and `TwoServers`, for every record and every state three servers can be in.
#[test]
fn never_moves_to_a_server_without_its_part_while_another_that_has_one_could_take_it() {
    let named = || std::iter::once(None).chain(SERVERS.map(Some));
    let some =
        |bits: usize| -> Vec<&str> { (0..3).filter(|n| bits >> n & 1 == 1).map(|n| SERVERS[n]).collect() };
    let mut moves = 0;
    for (fit, answering, told, long_quiet) in (0..1024).map(|n| (n & 7, n >> 3 & 7, n >> 6 & 7, n >> 9 == 1))
    {
        if fit & answering != 0 {
            continue; // A quiet server is not a fit one.
        }
        let able = ids(&some(if fit == 0 { answering } else { fit }));
        let (fit, answering, told) = (ids(&some(fit)), ids(&some(answering)), ids(&some(told)));
        let weighed = Weighed { fit: &fit, answering: &answering, told: &told, long_quiet };
        for (holder, standby) in named().flat_map(|h| named().map(move |s| (h.map(id), s.map(id)))) {
            let (h, s) = choose(holder.as_ref(), standby.as_ref(), weighed);
            let what = format!("{holder:?} {standby:?} {weighed:?}: {h:?} {s:?}");
            assert!(h.is_none() || h != s, "one server is both: {what}");
            assert!(s.iter().all(|s| fit.contains(s)), "one that does not call stands by: {what}");
            assert_eq!(
                h.is_none(),
                able.is_empty() && !holder.iter().any(|h| answering.contains(h)),
                "{what}"
            );
            if h == holder {
                continue;
            }
            moves += 1;
            let early = holder.iter().any(|old| fit.contains(old) || answering.contains(old) && !long_quiet);
            assert!(!early, "taken from a holder that serves: {what}");
            let new = h.iter().all(|new| told.contains(new));
            assert!(new || !able.iter().any(|s| told.contains(s)), "a told server could take it: {what}");
        }
    }
    assert!(moves > 1_000, "{moves}");
}
