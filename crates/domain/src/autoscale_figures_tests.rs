//! What relieves a busy server, and what evens two out, for an app with a memory figure of its own (decision 0257): it is
//! counted with what it needs on the server it would go to, and never gets less than it has.
//!
//! What is chosen is checked again as it is applied. `Autoscaler.tla` breaks without that for a move
//! (`must-fail-relieve`), and `Spreads.tla` for a spread (`must-fail-unchecked`).

use super::*;
use crate::autoscale::{PoolLimit, decide, still_valid};
use crate::autoscale_even::evening_out;
use crate::autoscale_even::tests::{app, holding, id, pool, project};
use crate::autoscale_load::tests::{cpu, loaded, steady};
use EnvTarget::Production;

const POLICY: fn() -> ScalingPolicy = ScalingPolicy::default;

/// What relieves a busy server: shop moves, or it spreads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    Move,
    Spread,
}

/// A quiet server that takes spreads, with `free_mb` of its memory free and an agent that takes figures.
fn takes(name: &str, free_mb: u64) -> PoolServer {
    let memory = PoolServer { memory_total_mb: 8192, memory_reserved_mb: 8192 - free_mb, ..older(name, 0) };
    PoolServer { takes_memory: true, ..memory }
}

/// The same with an agent from before figures.
fn older(name: &str, free_mb: u64) -> PoolServer {
    PoolServer {
        takes_spreads: true,
        memory_total_mb: 8192,
        memory_reserved_mb: 8192 - free_mb,
        ..loaded(name, 2, &[], vec![])
    }
}

/// s1, kept busy by shop with `memory_mb` set aside, which alone may go, beside docs.
fn busy_with(memory_mb: u64, by: By) -> PoolServer {
    let shop = AppLoad {
        memory_mb,
        movable: by == By::Move,
        may_spread: by == By::Spread,
        ..steady("shop", cpu(150, 2), 900)
    };
    let docs = AppLoad { movable: false, ..steady("docs", cpu(30, 2), 100) };
    PoolServer {
        takes_spreads: true,
        memory_reserved_mb: memory_mb + 512,
        ..loaded("s1", 2, &[85, 90, 95], vec![shop, docs])
    }
}

fn onto(to: &str, by: By) -> Scaling {
    let (from, to, project) = (id("s1"), id(to), project("shop"));
    match by {
        By::Move => Scaling::Relieve { from, to, project, environment: Production },
        By::Spread => Scaling::Spread { from, to, project },
    }
}

/// Where shop goes with `memory_mb` set aside. Of each server alone, the check as the choice is applied says the same.
#[track_caller]
fn goes_to(memory_mb: u64, by: By, servers: &[PoolServer]) -> Option<String> {
    let of = |others: &[PoolServer]| pool([&[busy_with(memory_mb, by)], others].concat());
    let chosen = |others: &[PoolServer]| {
        let pool = of(others);
        relief(&POLICY(), &pool, &pool.servers[0], true)
    };
    for server in servers {
        let decision = onto(server.id.as_str(), by);
        let valid = still_valid(&decision, &POLICY(), &of(servers));
        assert_eq!(valid, chosen(std::slice::from_ref(server)) == Some(decision), "{by:?} onto {server:?}");
    }
    chosen(servers).map(|decision| {
        let to = servers.iter().find(|s| decision == onto(s.id.as_str(), by));
        to.unwrap_or_else(|| panic!("{decision:?}")).id.to_string()
    })
}

#[test]
fn a_small_app_goes_where_its_figure_fits_and_the_agent_takes_it() {
    for by in [By::Move, By::Spread] {
        assert_eq!(goes_to(128, by, &[takes("s2", 200)]).as_deref(), Some("s2"), "{by:?}");
        assert_eq!(goes_to(128, by, &[takes("s2", 127)]), None, "{by:?}");
        assert_eq!(goes_to(128, by, &[older("s2", 200)]), None, "{by:?}: it needs 512 there");
        assert_eq!(goes_to(128, by, &[older("s2", 600)]).as_deref(), Some("s2"), "{by:?}");
    }
}

#[test]
fn a_large_app_never_goes_where_the_agent_would_give_it_less() {
    for by in [By::Move, By::Spread] {
        assert_eq!(goes_to(2048, by, &[older("s2", 3000)]), None, "{by:?}");
        let both = [older("s2", 3000), takes("s3", 2100)];
        assert_eq!(goes_to(2048, by, &both).as_deref(), Some("s3"), "{by:?}: though it has less free");
        assert_eq!(goes_to(2048, by, &[older("s2", 3000), takes("s3", 2000)]), None, "{by:?}");
    }
}

/// `weft_domain::placement::place_new` puts a new app there in the same order.
#[test]
fn a_small_app_goes_first_where_the_agent_takes_its_figure() {
    for by in [By::Move, By::Spread] {
        let both = [older("s2", 3000), takes("s3", 200)];
        assert_eq!(goes_to(128, by, &both).as_deref(), Some("s3"), "{by:?}");
        let full = [older("s2", 3000), takes("s3", 100)];
        assert_eq!(goes_to(128, by, &full).as_deref(), Some("s2"), "{by:?}: no other can take it");
    }
}

/// The store asks the home (`weft_testkit::spread_store_figures`), so what is chosen here is what it takes.
#[test]
fn a_busy_spread_spreads_further_with_what_the_home_has_set_aside() {
    let shop = |memory_mb, percent, spread| AppLoad {
        memory_mb,
        spread,
        movable: false,
        may_spread: true,
        ..steady("shop", cpu(percent, 2), 900)
    };
    let home = loaded("s0", 2, &[50, 50, 50], vec![shop(128, 100, false)]);
    let on_older =
        PoolServer { takes_spreads: true, ..loaded("s1", 2, &[85, 90, 95], vec![shop(512, 180, true)]) };
    let pool = pool(vec![home, on_older, takes("s2", 200)]);
    let decision = onto("s2", By::Spread);
    assert_eq!(relief(&POLICY(), &pool, &pool.servers[1], true), Some(decision.clone()));
    assert!(still_valid(&decision, &POLICY(), &pool));
}

#[test]
fn an_app_with_the_default_goes_by_free_memory_alone() {
    for by in [By::Move, By::Spread] {
        assert_eq!(goes_to(512, by, &[older("s2", 3000), takes("s3", 2100)]).as_deref(), Some("s2"));
        assert_eq!(goes_to(512, by, &[older("s2", 2100), takes("s3", 3000)]).as_deref(), Some("s3"));
        assert_eq!(goes_to(512, by, &[older("s2", 511), takes("s3", 511)]), None);
    }
}

#[test]
fn with_only_servers_left_that_would_give_it_less_the_answer_is_as_with_none_quiet() {
    for by in [By::Move, By::Spread] {
        for (max_servers, answer) in [(3, Scaling::ScaleOut), (2, Scaling::Hold(HoldReason::AtMaxServers))] {
            let decided = |other: PoolServer| {
                let pool = Pool {
                    limit: PoolLimit::of(max_servers, 0, 0),
                    ..pool(vec![busy_with(2048, by), other])
                };
                decide(&POLICY(), &pool, None, Timestamp::from_millis(10_000_000))
            };
            let at_work =
                PoolServer { load: loaded("s2", 2, &[50, 50, 50], vec![]).load, ..older("s2", 4000) };
            assert_eq!(decided(older("s2", 4000)), answer, "{by:?}");
            assert_eq!(decided(at_work), answer, "{by:?}");
        }
    }
}

/// `Autoscaler.tla` holds that evening out ends: the server an app goes to is never the fuller one then, with what the
/// app needs there.
#[test]
fn evening_out_counts_what_the_app_needs_on_the_emptier_server() {
    let small = || AppLoad { memory_mb: 128, ..app("shop", Production) };
    let large = || AppLoad { memory_mb: 2048, ..app("shop", Production) };
    let goes = |app: AppLoad, rest: u64, to: PoolServer| {
        let mut from = holding("s1", 4096, vec![app]);
        from.memory_reserved_mb += rest;
        let pool = pool(vec![from, to]);
        let even =
            Scaling::Even { from: id("s1"), to: id("s2"), project: project("shop"), environment: Production };
        let named = evening_out(&POLICY(), &pool);
        assert_eq!(still_valid(&even, &POLICY(), &pool), named == Some(even), "{pool:?}");
        named.is_some()
    };
    let empty = |total: u64, takes_memory: bool| PoolServer { takes_memory, ..holding("s2", total, vec![]) };
    assert!(goes(small(), 1400, empty(1200, true)), "128 of 1200 there, 1400 of 4096 here");
    assert!(!goes(small(), 1400, empty(1200, false)), "512 of 1200 would be the fuller");
    assert!(goes(small(), 1400, empty(4096, false)), "512 of 4096 is not");
    assert!(goes(large(), 2000, empty(8192, true)));
    assert!(!goes(large(), 2000, empty(8192, false)), "it would have 512 there");
}
