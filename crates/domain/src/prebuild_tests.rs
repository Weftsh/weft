use std::collections::BTreeSet;

use super::*;
use crate::connect::Arch;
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
        arch: None,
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
        takes_memory: false,
        runs_services: false,
        services_mb: 0,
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
    let itself = [record("srv_a", "build", true)];
    assert!(!hands_builds_over(&id("srv_a"), &itself, true, now()), "a server is not its own build server");
    assert!(!may_build_for(&itself[0], &itself[0], now()), "nor when it carries the label");
}

#[test]
fn a_build_server_builds_for_a_server_unless_their_processors_are_known_to_differ() {
    let (x86, arm) = (Some(Arch::X86_64), Some(Arch::Aarch64));
    for (apps, builds, may) in [
        (x86, x86, true),
        (x86, arm, false),
        (arm, x86, false),
        (x86, None, true),
        (None, arm, true),
        (None, None, true),
    ] {
        let team = [
            ServerRecord { arch: apps, ..record("srv_a", "prod,preview", false) },
            ServerRecord { arch: builds, ..record("srv_b", "build", true) },
        ];
        assert_eq!(may_build_for(&team[1], &team[0], now()), may, "{builds:?} for {apps:?}");
        assert_eq!(hands_builds_over(&id("srv_a"), &team, true, now()), may, "{builds:?} for {apps:?}");
    }
    let away = ServerRecord { last_seen: Timestamp::from_millis(0), ..record("srv_b", "build", true) };
    assert!(!may_build_for(&away, &record("srv_a", "prod", false), now()), "nor while it is offline");
}

/// A team with nothing labelled by hand: both servers carry every label.
#[test]
fn an_idle_server_builds_for_a_busy_one_only_when_every_point_of_the_rule_holds() {
    let x86 = |record: ServerRecord| ServerRecord { arch: Some(Arch::X86_64), ..record };
    let busy = x86(record("srv_1", "prod,preview,build", true));
    let idle = x86(record("srv_2", "prod,preview,build", true));
    assert!(may_build_for_busy(&idle, &busy, true, true, now()));
    assert!(!may_build_for_busy(&idle, &busy, false, true, now()), "1: no bucket to hand it over in");
    assert!(!may_build_for_busy(&idle, &busy, true, false, now()), "2: the app's server is not at work");
    assert!(!may_build_for_busy(&busy, &busy, true, true, now()), "2: it is the app's server itself");
    let quiet = ServerRecord { last_seen: Timestamp::from_millis(0), ..idle.clone() };
    let draining = ServerRecord { standing: Standing::Draining, ..idle.clone() };
    let no_label = ServerRecord { labels: labels("prod"), ..idle.clone() };
    let older = ServerRecord { builds_ahead: false, ..idle };
    for (may_not, why) in
        [(quiet, "offline"), (draining, "on its way out"), (no_label, "no `build`"), (older, "older agent")]
    {
        assert!(!may_build_for_busy(&may_not, &busy, true, true, now()), "3: {why}");
    }
}

#[test]
fn a_busy_server_that_carries_build_is_helped_only_by_one_known_to_have_its_kind_of_processor() {
    let (x86, arm) = (Some(Arch::X86_64), Some(Arch::Aarch64));
    for (apps, builds, carries, does_not) in [
        (x86, x86, true, true),
        (arm, arm, true, true),
        (x86, arm, false, false),
        (arm, x86, false, false),
        (x86, None, false, true),
        (None, x86, false, true),
        (None, None, false, true),
    ] {
        let idle = ServerRecord { arch: builds, ..record("srv_2", "build", true) };
        for (labelled, may) in [("prod,preview,build", carries), ("prod,preview", does_not)] {
            let busy = ServerRecord { arch: apps, ..record("srv_1", labelled, true) };
            let answer = may_build_for_busy(&idle, &busy, true, true, now());
            assert_eq!(answer, may, "{builds:?} for {apps:?}, which carries {labelled}");
        }
    }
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
