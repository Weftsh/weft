//! No app goes to a server known to have another kind of processor than the one it runs on (decision 0094).

use std::collections::BTreeSet;

use super::*;
use crate::autoscale_load::AppLoad;
use crate::autoscale_load::tests::{cpu, loaded, steady};
use crate::autoscale_spread::spreading;
use crate::autoscale_words::explain;
use crate::connect::Arch;
use crate::ids::TeamId;
use crate::spreads::{Spread, SpreadPhase};

const NOW: Timestamp = Timestamp::from_millis(10_000_000);
const X86: Option<Arch> = Some(Arch::X86_64);
const ARM: Option<Arch> = Some(Arch::Aarch64);

fn id(s: &str) -> ServerId {
    ServerId::parse(s).unwrap()
}

fn shop() -> ProjectId {
    ProjectId::parse("shop").unwrap()
}

fn blog() -> ProjectId {
    ProjectId::parse("blog").unwrap()
}

/// A server a team connected, whose agent takes spreads, with a processor of `arch`.
fn of(arch: Option<Arch>, server: PoolServer) -> PoolServer {
    PoolServer { arch, takes_spreads: true, removable: false, ..server }
}

/// s1, busy with shop's production, which may spread where `may_spread`, and docs'.
fn busy_one(arch: Option<Arch>, may_spread: bool) -> PoolServer {
    let shop = AppLoad { may_spread, ..steady("shop", cpu(150, 2), 900) };
    of(arch, loaded("s1", 2, &[85, 90, 95], vec![shop, steady("docs", cpu(30, 2), 300)]))
}

fn empty(id: &str, arch: Option<Arch>) -> PoolServer {
    of(arch, loaded(id, 2, &[], vec![]))
}

fn pool(servers: Vec<PoolServer>) -> Pool {
    Pool {
        servers,
        waiting_mb: 0,
        waited_for: BTreeSet::new(),
        limit: PoolLimit::of(9, 0, 0),
        spreads: vec![],
        under_way: vec![],
        wait_for_memory: BTreeSet::new(),
    }
}

fn decide_now(pool: &Pool) -> Scaling {
    decide(&ScalingPolicy::default(), pool, None, NOW)
}

fn moved(to: &str) -> Scaling {
    Scaling::Relieve { from: id("s1"), to: id(to), project: shop(), environment: EnvTarget::Production }
}

fn spread(to: &str) -> Scaling {
    Scaling::Spread { from: id("s1"), to: id(to), project: shop() }
}

/// Every pair of kinds, and whether they are known to differ.
const PAIRS: [(Option<Arch>, Option<Arch>, bool); 6] = [
    (X86, X86, false),
    (X86, ARM, true),
    (ARM, X86, true),
    (X86, None, false),
    (None, ARM, false),
    (None, None, false),
];

#[test]
fn moves_an_app_only_where_its_build_runs() {
    for (from, to, differ) in PAIRS {
        let looked = pool(vec![busy_one(from, false), empty("s2", to)]);
        let expected = if differ { Scaling::ScaleOut } else { moved("s2") };
        assert_eq!(decide_now(&looked), expected, "{from:?} to {to:?}");
        assert_eq!(
            still_valid(&moved("s2"), &ScalingPolicy::default(), &looked),
            !differ,
            "asked again: {from:?} to {to:?}"
        );
    }
    let roomier = pool(vec![
        busy_one(X86, false),
        empty("s2", ARM),
        PoolServer { memory_total_mb: 2048, ..empty("s3", X86) },
    ]);
    assert_eq!(decide_now(&roomier), moved("s3"), "s2 has more room, and another kind");
}

#[test]
fn spreads_a_production_only_where_its_build_runs() {
    for (from, to, differ) in PAIRS {
        let looked = pool(vec![busy_one(from, true), empty("s2", to)]);
        let expected = if differ { Scaling::ScaleOut } else { spread("s2") };
        assert_eq!(decide_now(&looked), expected, "{from:?} to {to:?}");
        assert_eq!(
            still_valid(&spread("s2"), &ScalingPolicy::default(), &looked),
            !differ,
            "asked again: {from:?} to {to:?}"
        );
    }
}

#[test]
fn a_spread_differs_from_no_server_that_runs_its_production() {
    // s1 has not said its kind and runs shop as a spread of s4's, which is x86_64: so is the build s1 took.
    let home = of(X86, loaded("s4", 2, &[50, 50, 50], vec![steady("shop", cpu(100, 2), 900)]));
    let spreads = vec![Spread {
        team: TeamId::first(),
        project: shop(),
        server: id("s1"),
        memory_mb: 512,
        phase: SpreadPhase::Serving,
        made_at: Timestamp::from_millis(1),
        left_at: None,
    }];
    let servers = vec![busy_one(None, true), empty("s2", ARM), home];
    let looked = Pool { spreads, ..pool(servers) };
    assert!(!still_valid(&spread("s2"), &ScalingPolicy::default(), &looked));
    assert_ne!(decide_now(&looked), spread("s2"));
}

#[test]
fn adds_no_server_after_one_whose_kind_relieves_nothing() {
    let made = PoolServer { removable: true, ..empty("s2", ARM) };
    let looked = pool(vec![busy_one(X86, true), made.clone()]);
    assert_eq!(decide_now(&looked), Scaling::Hold(HoldReason::Steady), "the next one would be as s2 is");
    let waiting = Pool { waiting_mb: 512, ..looked };
    assert_eq!(decide_now(&waiting), Scaling::ScaleOut, "an app that waits runs on either kind");
    let alike = pool(vec![busy_one(ARM, true), made]);
    assert_eq!(decide_now(&alike), spread("s2"));
}

/// s1, aarch64, which no server here relieves; s2, x86_64 and as busy, with apps of its own; and `rest`: in both
/// orders of the busy two.
fn two_busy(rest: &[PoolServer]) -> [Pool; 2] {
    let apps = vec![
        AppLoad { may_spread: true, ..steady("blog", cpu(150, 2), 900) },
        steady("wiki", cpu(30, 2), 300),
    ];
    let other = of(X86, loaded("s2", 2, &[85, 90, 95], apps));
    let two = [busy_one(ARM, true), other];
    let turned = [two[1].clone(), two[0].clone()];
    [two, turned].map(|busy| pool([&busy[..], rest].concat()))
}

#[test]
fn a_busy_server_nothing_relieves_keeps_no_other_from_relief() {
    let made = PoolServer { removable: true, ..empty("s3", X86) };
    let policy = ScalingPolicy::default();
    let expected = Scaling::Spread { from: id("s2"), to: id("s3"), project: blog() };
    for looked in two_busy(std::slice::from_ref(&made)) {
        assert_eq!(decide_now(&looked), expected);
        assert_eq!(spreading(&policy, &looked, None, NOW), expected, "with no cloud to add servers in");
    }
    let moves = PoolServer { takes_spreads: false, ..made };
    let expected = Scaling::Relieve {
        from: id("s2"),
        to: id("s3"),
        project: blog(),
        environment: EnvTarget::Production,
    };
    for looked in two_busy(&[moves]) {
        assert_eq!(decide_now(&looked), expected);
    }
}

#[test]
fn adds_a_server_for_the_busy_one_it_may_relieve_and_names_that_one() {
    // s3 stands quiet for nothing beside s1, and has no room for s2's apps: one more helps s2 alone.
    let full = PoolServer { memory_reserved_mb: 3900, removable: true, ..empty("s3", X86) };
    for looked in two_busy(&[full]) {
        assert_eq!(decide_now(&looked), Scaling::ScaleOut);
        let why = explain(&Scaling::ScaleOut, &ScalingPolicy::default(), &looked);
        assert!(why.contains("; s2's apps used 85%, 90% and 95%"), "{why}");
    }
}

#[test]
fn a_busy_server_nothing_relieves_keeps_no_spread_from_ending() {
    let quiet_blog = |name: &str| of(X86, loaded(name, 2, &[5, 5, 5], vec![steady("blog", cpu(10, 2), 100)]));
    let spreads = vec![Spread {
        team: TeamId::first(),
        project: blog(),
        server: id("s3"),
        memory_mb: 512,
        phase: SpreadPhase::Serving,
        made_at: Timestamp::from_millis(1),
        left_at: None,
    }];
    let made = PoolServer { removable: true, ..quiet_blog("s3") };
    let looked = Pool { spreads, ..pool(vec![busy_one(ARM, true), quiet_blog("s2"), made]) };
    let expected = Scaling::EndSpread { project: blog(), server: id("s3") };
    assert_eq!(decide_now(&looked), expected);
}
