use std::collections::BTreeSet;

use super::*;
use crate::ids::TeamId;

const NOW: u64 = 1_000_000;

fn now() -> Timestamp {
    Timestamp::from_millis(NOW)
}

fn labels(text: &str) -> BTreeSet<ServerLabel> {
    ServerLabel::parse_set(text).unwrap()
}

fn record(id: &str, labelled: &str, builds_ahead: bool) -> ServerRecord {
    ServerRecord {
        id: ServerId::parse(id).unwrap(),
        team: TeamId::first(),
        agent_version: "0.1.0".to_owned(),
        first_seen: Timestamp::from_millis(0),
        last_seen: now(),
        memory_mb: Some(4096),
        cpus: Some(2),
        address: None,
        standing: Standing::Active,
        labels: labels(labelled),
        updates_itself: false,
        router_down: false,
        edge_ready: false,
        edge_address: None,
        builds_ahead,
        plain_processes: false,
        takes_spreads: false,
        router_key: None,
        held: Default::default(),
        offline_since: None,
        bucket_away: None,
        router_version: None,
    }
}

fn id(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

#[test]
fn a_build_server_is_active_online_labelled_build_and_says_it_builds_ahead() {
    assert!(builds_for_others(&record("srv_b", "build", true), now()));
    assert!(
        !builds_for_others(&record("srv_b", "build", false), now()),
        "an older agent runs what it builds"
    );
    assert!(!builds_for_others(&record("srv_b", "prod,preview", true), now()), "not labelled build");
    let quiet = ServerRecord { last_seen: Timestamp::from_millis(0), ..record("srv_b", "build", true) };
    assert!(!builds_for_others(&quiet, now()), "offline");
    let draining = ServerRecord { standing: Standing::Draining, ..record("srv_b", "build", true) };
    assert!(!builds_for_others(&draining, now()), "on its way out");
}

#[test]
fn hands_builds_over_only_from_a_server_without_build_with_a_bucket_and_a_build_server_online() {
    let team = [record("srv_a", "prod,preview", false), record("srv_b", "build", true)];
    assert!(hands_builds_over(&id("srv_a"), &team, true, now()));
    assert!(!hands_builds_over(&id("srv_a"), &team, false, now()), "no bucket to hand it over in");
    assert!(!hands_builds_over(&id("srv_b"), &team, true, now()), "it builds its own");
    assert!(!hands_builds_over(&id("srv_new"), &team, true, now()), "not on record: every label");
    let away = [team[0].clone(), ServerRecord { last_seen: Timestamp::from_millis(0), ..team[1].clone() }];
    assert!(!hands_builds_over(&id("srv_a"), &away, true, now()), "no build server online: it builds itself");
    let itself = [record("srv_a", "prod", true)];
    assert!(!build_server_online(&id("srv_a"), &itself, now()), "a server is not its own build server");
}

#[test]
fn says_which_build_server_failed_and_when_build_servers_stopped_responding() {
    assert_eq!(
        built_on(&id("srv_b"), "npm run build exited with 1"),
        "built on srv_b: npm run build exited with 1"
    );
    assert_eq!(prebuild_failed("built on srv_b: no package.json"), "built on srv_b: no package.json");
    assert_eq!(prebuild_failed(STOPPED_RESPONDING), "the build server stopped responding on every attempt");
}
