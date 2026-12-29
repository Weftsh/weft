//! Which routers a pass asks when agents are quiet, and what it chooses by their answers (the model's `Keeps`, `Able`
//! and `Eligible`).

use super::*;
use crate::edge_chosen::to_ask;

pub(super) fn ids(names: &[&str]) -> Vec<ServerId> {
    names.iter().map(|name| id(name)).collect()
}

pub(super) fn sorted(fit: &[&str], quiet: &[&str]) -> SortedOut {
    let unfit = ids(quiet).into_iter().map(|server| (server, Unfit::Offline)).collect();
    SortedOut { fit: ids(fit), quiet: ids(quiet), unfit }
}

/// One whose agent is quiet and that cannot hold the address for another reason too is never asked, so never takes it.
#[test]
fn counts_as_quiet_only_a_server_that_lacks_nothing_but_its_agents_calls() {
    let quiet = |name| ServerRecord { last_seen: Timestamp::from_millis(0), ..server(name) };
    let servers = [
        server("srv_fit"),
        ServerRecord { memory_mb: Some(2048), ..quiet("srv_a") },
        ServerRecord { memory_mb: Some(8192), router_down: true, ..quiet("srv_b") },
        quiet("srv_unready"),
        ServerRecord { standing: Standing::Draining, ..quiet("srv_draining") },
        ServerRecord { standing: Standing::Retired, ..quiet("srv_retired") },
        ServerRecord { labels: ServerLabel::parse_set("preview").unwrap(), ..quiet("srv_previews") },
        quiet("srv_away"),
        quiet("srv_ssh"),
        quiet("srv_unsaid"),
        ServerRecord { router_down: true, ..server("srv_routerless") },
    ]
    .map(|s| ServerRecord { edge_ready: s.id != id("srv_unready"), ..s });
    let here = servers.iter().filter(|s| !ids(&["srv_away", "srv_ssh", "srv_unsaid"]).contains(&s.id));
    let unsaid = CloudServer { machine: None, ..made_in("srv_unsaid", "fsn1") };
    let made: Vec<CloudServer> =
        here.map(|s| made_in(s.id.as_str(), "fsn1")).chain([made_in("srv_away", "ash"), unsaid]).collect();
    let now = Timestamp::from_millis(NOW);
    let sorted = sort_out(&servers, &[], &made, CloudKind::Hetzner, Some("fsn1"), now);
    assert_eq!(sorted.fit, ids(&["srv_fit"]));
    assert_eq!(
        sorted.quiet,
        ids(&["srv_b", "srv_a"]),
        "in placement's order, whatever each last said of its router"
    );
    for (name, why) in [
        ("srv_a", Unfit::Offline),
        ("srv_unready", Unfit::NoInterface),
        ("srv_draining", Unfit::Leaving),
        ("srv_retired", Unfit::Leaving),
        ("srv_previews", Unfit::NotProduction),
        ("srv_away", Unfit::AnotherRegion),
        ("srv_ssh", Unfit::Elsewhere),
        ("srv_unsaid", Unfit::NotSaidYet),
        ("srv_routerless", Unfit::RouterDown),
    ] {
        assert_eq!(sorted.unfit.get(&id(name)), Some(&why), "{name}");
    }
}

#[test]
fn asks_a_quiet_holder_until_it_was_quiet_too_long_and_every_quiet_server_when_none_is_fit() {
    let holder = id("srv_a");
    let ask = |long_quiet, fit: &[&str], quiet: &[&str]| {
        to_ask(Some(&holder), long_quiet, &sorted(fit, quiet), &ids(&["srv_b"]))
    };
    assert_eq!(ask(false, &["srv_a"], &["srv_b"]), [], "the holder is fit");
    assert_eq!(ask(false, &["srv_b"], &["srv_c", "srv_a"]), ids(&["srv_a"]));
    assert_eq!(ask(true, &["srv_b"], &["srv_c", "srv_a"]), [], "its table is too old, whatever it answers");
    assert_eq!(ask(false, &["srv_b"], &["srv_c"]), [], "the holder drains, say");
    for long_quiet in [false, true] {
        assert_eq!(ask(long_quiet, &[], &["srv_c", "srv_a"]), ids(&["srv_c", "srv_a"]));
    }
    assert_eq!(to_ask(None, false, &sorted(&["srv_b"], &["srv_c"]), &[]), []);
    assert_eq!(to_ask(None, false, &sorted(&[], &["srv_c"]), &[]), ids(&["srv_c"]));
}

/// The rules in their order, each with what comes before it out of the way.
#[test]
fn chooses_by_who_calls_first_and_then_by_whose_router_answers() {
    let (a, b) = (id("srv_a"), id("srv_b"));
    let from = |fit: &[&str], answering: &[&str]| {
        let (holder, standby) = choose(Some(&a), Some(&b), &ids(fit), &ids(answering));
        [holder, standby].map(|server| server.map_or_else(|| "none".to_owned(), |id| id.to_string()))
    };
    assert_eq!(from(&["srv_c", "srv_a", "srv_b"], &[]), ["srv_a", "srv_b"], "1. a holder that calls");
    assert_eq!(from(&["srv_c", "srv_b"], &["srv_a"]), ["srv_a", "srv_b"], "2. a quiet one that answers");
    assert_eq!(from(&["srv_c"], &["srv_a"]), ["srv_a", "srv_c"], "2. and one that calls stands by");
    assert_eq!(from(&["srv_c", "srv_b"], &[]), ["srv_b", "srv_c"], "3. the standby");
    assert_eq!(from(&["srv_d", "srv_c"], &[]), ["srv_d", "srv_c"], "3. the next that calls");
    assert_eq!(from(&[], &["srv_c", "srv_b", "srv_a"]), ["srv_a", "none"], "4. the holder that answers");
    assert_eq!(from(&[], &["srv_c", "srv_b"]), ["srv_b", "none"], "4. the standby that answers");
    assert_eq!(from(&[], &["srv_d", "srv_c"]), ["srv_d", "none"], "4. any other that answers");
    assert_eq!(from(&[], &[]), ["none", "none"], "5. nobody");
    assert_eq!(choose(None, None, &[], &ids(&["srv_c"])), (Some(id("srv_c")), None), "one that is back");
}

#[test]
fn says_why_a_quiet_holder_lost_the_address() {
    let before = record(Some("srv_1"), Some("srv_2"));
    for (unfit, why) in [
        (Unfit::NotReached, "srv_1 went offline and its router was not reached"),
        (Unfit::LongQuiet, "srv_1's agent has not called for 5 minutes"),
    ] {
        let (what, _) = changed(&before, Some(&id("srv_2")), None, &|_| Some(unfit)).unwrap();
        assert_eq!(what, format!("srv_2 took the edge address 203.0.113.50 from srv_1: {why}"));
    }
}

/// Of the servers that are fit and of those that are quiet, one without a service comes first.
#[test]
fn a_service_leaves_its_server_less_free_memory_for_the_address() {
    let of = |name: &str, last_seen: u64, services_mb: u64| ServerRecord {
        last_seen: Timestamp::from_millis(last_seen),
        memory_mb: Some(2048),
        services_mb,
        ..server(name)
    };
    let all = [of("srv_a", NOW, 512), of("srv_b", NOW, 0), of("srv_c", 0, 512), of("srv_d", 0, 0)];
    let made = all.clone().map(|s| made_in(s.id.as_str(), "fsn1"));
    let now = Timestamp::from_millis(NOW);
    let sorted = sort_out(&all, &[], &made, CloudKind::Hetzner, Some("fsn1"), now);
    assert_eq!((sorted.fit, sorted.quiet), (vec![id("srv_b"), id("srv_a")], vec![id("srv_d"), id("srv_c")]));
}
