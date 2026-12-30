//! A server with a marketplace service on it is neither drained nor destroyed by the autoscaler, since a service never
//! moves (`NoDrainOfServices` and `ServicesOnLiveServers` in `specs/tla/Autoscaler.tla`), and holds up nothing else.

use std::collections::BTreeSet;

use super::*;
use crate::autoscale_load::tests::{cpu, loaded, steady};

const NOW: Timestamp = Timestamp::from_millis(10_000_000);

fn id(s: &str) -> ServerId {
    ServerId::parse(s).unwrap()
}

fn pool(servers: Vec<PoolServer>, waiting_mb: u64) -> Pool {
    Pool {
        servers,
        waiting_mb,
        waited_for: BTreeSet::new(),
        limit: PoolLimit::of(5, 0, 0),
        spreads: vec![],
        under_way: vec![],
        wait_for_memory: BTreeSet::new(),
    }
}

fn decided(pool: &Pool) -> Scaling {
    decide(&ScalingPolicy::default(), pool, None, NOW)
}

fn valid(decision: &Scaling, pool: &Pool) -> bool {
    still_valid(decision, &ScalingPolicy::default(), pool)
}

/// An active server with `apps` quiet apps of 512 MB, of its 4096.
fn with_apps(name: &str, apps: usize) -> PoolServer {
    let apps = (1..=apps).map(|i| steady(&format!("prj_{name}_{i}"), cpu(5, 2), 100)).collect();
    loaded(name, 2, &[], apps)
}

fn serving(server: PoolServer) -> PoolServer {
    PoolServer { has_services: true, ..server }
}

fn draining(server: PoolServer) -> PoolServer {
    PoolServer { state: PoolState::Draining, ..server }
}

#[test]
fn drains_no_server_with_a_service() {
    let beside = |lightest| pool(vec![lightest, with_apps("s2", 1), with_apps("s3", 1)], 0);
    assert_eq!(decided(&beside(with_apps("s1", 0))), Scaling::Drain(id("s1")));
    let served = beside(serving(with_apps("s1", 0)));
    assert_eq!(decided(&served), Scaling::Drain(id("s2")), "the lightest without one");
    assert!(!valid(&Scaling::Drain(id("s1")), &served), "re-checked as it is applied");
    let all = pool(vec![serving(with_apps("s1", 0)), serving(with_apps("s2", 0))], 0);
    assert_eq!(decided(&all), Scaling::Hold(HoldReason::Steady));
}

#[test]
fn destroys_no_drained_server_with_a_service_though_it_runs_no_apps() {
    let beside = |drained| pool(vec![draining(drained), with_apps("s2", 1)], 0);
    assert_eq!(decided(&beside(with_apps("s1", 0))), Scaling::Destroy(id("s1")));
    let served = beside(serving(with_apps("s1", 0)));
    assert_eq!(decided(&served), Scaling::Hold(HoldReason::Steady));
    assert!(!valid(&Scaling::Destroy(id("s1")), &served), "re-checked as it is applied");
}

#[test]
fn scales_in_another_server_while_one_with_a_service_drains() {
    let drained = || draining(serving(with_apps("s1", 0)));
    let quiet = pool(vec![drained(), with_apps("s2", 1), with_apps("s3", 0)], 0);
    assert_eq!(decided(&quiet), Scaling::Drain(id("s3")));
    let emptied = pool(vec![drained(), with_apps("s2", 1), draining(with_apps("s3", 0))], 0);
    assert_eq!(decided(&emptied), Scaling::Destroy(id("s3")));
}

#[test]
fn puts_a_drained_server_with_a_service_back_to_work_when_apps_wait() {
    let waits = pool(vec![draining(serving(with_apps("s1", 0))), with_apps("s2", 8)], 512);
    assert_eq!(decided(&waits), Scaling::Undrain(id("s1")));
    assert!(valid(&Scaling::Undrain(id("s1")), &waits));
}

/// Each move the rule makes without a service is the one it makes with one, on the server left or on the one gone to.
#[test]
fn apps_move_to_and_from_a_server_with_a_service() {
    let busy = vec![steady("prj_a", cpu(150, 2), 900), steady("prj_b", cpu(120, 2), 300)];
    let relieved = [loaded("s1", 2, &[85, 90, 95], busy), with_apps("s2", 1)];
    let evened = [with_apps("s1", 7), with_apps("s2", 1)];
    for ([from, to], relieves) in [(relieved, true), (evened, false)] {
        let without = decided(&pool(vec![from.clone(), to.clone()], 0));
        match &without {
            Scaling::Relieve { from, to, .. } if relieves => assert_eq!((from, to), (&id("s1"), &id("s2"))),
            Scaling::Even { from, to, .. } if !relieves => assert_eq!((from, to), (&id("s1"), &id("s2"))),
            other => panic!("{other:?}"),
        }
        for servers in [vec![serving(from.clone()), to.clone()], vec![from, serving(to)]] {
            let served = pool(servers, 0);
            assert_eq!(decided(&served), without);
            assert!(valid(&without, &served));
        }
    }
}

/// Every pool of three servers, each in any state, with an app or none and a service or none.
#[test]
fn no_pool_has_a_server_with_a_service_drained_or_destroyed() {
    let states = [PoolState::Provisioning, PoolState::Active, PoolState::Draining];
    let kinds: Vec<_> = states
        .into_iter()
        .flat_map(|state| [(state, 0, false), (state, 0, true), (state, 1, false), (state, 1, true)])
        .collect();
    let server =
        |name, (state, apps, has_services)| PoolServer { state, has_services, ..with_apps(name, apps) };
    for (a, b, c) in kinds
        .iter()
        .flat_map(|a| kinds.iter().map(move |b| (a, b)))
        .flat_map(|(a, b)| kinds.iter().map(move |c| (*a, *b, *c)))
    {
        for waiting_mb in [0, 512] {
            let pool = pool(vec![server("s1", a), server("s2", b), server("s3", c)], waiting_mb);
            let decision = decided(&pool);
            assert!(valid(&decision, &pool), "{decision:?} on {pool:?}");
            for s in pool.servers.iter().filter(|s| s.has_services) {
                for takes_away in [Scaling::Drain(s.id.clone()), Scaling::Destroy(s.id.clone())] {
                    assert_ne!(decision, takes_away, "{pool:?}");
                    assert!(!valid(&takes_away, &pool), "{takes_away:?} on {pool:?}");
                }
            }
        }
    }
}
