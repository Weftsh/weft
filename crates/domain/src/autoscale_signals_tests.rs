//! The autoscaler's load signals (decision 0093): busy servers relieved or given a server, the warm spare, and
//! scale-in weighing CPU.

use proptest::prelude::*;

use super::*;
use crate::autoscale_load::Busy;
use crate::autoscale_load::tests::{app, cpu, loaded, steady};
use crate::autoscale_words::{busy_words, explain};

fn id(s: &str) -> ServerId {
    ServerId::parse(s).unwrap()
}

fn project(s: &str) -> ProjectId {
    ProjectId::parse(s).unwrap()
}

const NOW: Timestamp = Timestamp::from_millis(10_000_000);

fn decide_now(servers: Vec<PoolServer>, max_servers: u32) -> Scaling {
    decide(
        &ScalingPolicy::default(),
        &Pool { servers, waiting_mb: 0, max_servers, spreads: vec![] },
        None,
        NOW,
    )
}

/// A server whose two apps used 85%, 90% and 95% of its two processors, prj_a the most.
fn busy_one() -> PoolServer {
    loaded("s1", 2, &[85, 90, 95], vec![steady("prj_a", cpu(150, 2), 900), steady("prj_b", cpu(120, 2), 300)])
}

fn relieve(to: &str, app: &str) -> Scaling {
    Scaling::Relieve { from: id("s1"), to: id(to), project: project(app), environment: EnvTarget::Production }
}

#[test]
fn moves_the_busiest_app_off_a_busy_server_to_the_quiet_one_with_the_most_room() {
    let calm = loaded("s2", 2, &[10, 10, 10], vec![steady("prj_c", cpu(30, 2), 100)]);
    assert_eq!(decide_now(vec![busy_one(), calm.clone()], 3), relieve("s2", "prj_a"));
    let empty = loaded("s3", 2, &[], vec![]);
    assert_eq!(decide_now(vec![busy_one(), calm, empty], 3), relieve("s3", "prj_a"));
}

#[test]
fn moves_the_app_answering_slower_first() {
    let mut asked = vec![1_000; 12];
    asked.extend([1_600; 3]);
    let took = [vec![100_000; 12], vec![450_000; 3]].concat();
    let apps = vec![steady("prj_a", cpu(60, 2), 900), app("prj_slow", cpu(30, 2), asked, took)];
    let slowing = loaded("s1", 2, &[30, 30, 30], apps);
    let calm = loaded("s2", 2, &[10, 10, 10], vec![steady("prj_c", cpu(30, 2), 100)]);
    assert_eq!(decide_now(vec![slowing, calm], 3), relieve("s2", "prj_slow"));
}

#[test]
fn adds_a_server_for_a_busy_one_when_no_quiet_server_has_room_then_moves_an_app_to_it() {
    let warm = loaded("s2", 2, &[50, 50, 50], vec![steady("prj_c", cpu(150, 2), 100)]);
    let servers = vec![busy_one(), warm];
    assert_eq!(decide_now(servers.clone(), 3), Scaling::ScaleOut);
    let pool = Pool { servers: servers.clone(), waiting_mb: 0, max_servers: 3, spreads: vec![] };
    assert_eq!(
        explain(&Scaling::ScaleOut, &ScalingPolicy::default(), &pool),
        "apps set aside 1536 of 8192 MB on active servers (18%); s1's apps used 85%, 90% and 95% of its 2 processors \
         in the last 3 minutes, above 80%, and no quiet server has room for one of its apps"
    );
    assert_eq!(decide_now(servers.clone(), 2), Scaling::Hold(HoldReason::AtMaxServers), "at the limit");
    let booting = PoolServer { state: PoolState::Provisioning, ..loaded("s3", 2, &[], vec![]) };
    assert_eq!(
        decide_now([servers.clone(), vec![booting]].concat(), 3),
        Scaling::Hold(HoldReason::ServerBooting)
    );
    let booted = loaded("s3", 2, &[], vec![]);
    assert_eq!(decide_now([servers, vec![booted]].concat(), 3), relieve("s3", "prj_a"));
}

#[test]
fn cools_down_before_moving_another_app() {
    let pool = Pool {
        servers: vec![busy_one(), loaded("s2", 2, &[], vec![])],
        waiting_mb: 0,
        max_servers: 3,
        spreads: vec![],
    };
    let decided = decide(&ScalingPolicy::default(), &pool, Some(NOW), NOW);
    assert_eq!(decided, Scaling::Hold(HoldReason::CoolingDown));
}

#[test]
fn says_which_server_is_busy_and_where_its_app_goes() {
    let pool = Pool {
        servers: vec![busy_one(), loaded("s2", 2, &[], vec![])],
        waiting_mb: 0,
        max_servers: 3,
        spreads: vec![],
    };
    assert_eq!(
        explain(&relieve("s2", "prj_a"), &ScalingPolicy::default(), &pool),
        "s1's apps used 85%, 90% and 95% of its 2 processors in the last 3 minutes, above 80%; s2 is quiet and has \
         room for it"
    );
}

#[test]
fn says_why_an_app_answering_slower_or_rising_requests_make_a_server_busy() {
    let policy = ScalingPolicy::default();
    let server = busy_one();
    let slower =
        Busy::Slower { app: 1, p95_us: 1_250_000, before_us: 300_000, requests: 3_400, before: 1_200 };
    assert_eq!(
        busy_words(&server, &slower, &policy),
        "prj_b's production on s1 took up to 1.2 s to answer 95 in 100 requests in each of the last 3 minutes, \
         against 300 ms before, asked at least 3400 times a minute against 1200"
    );
    let rising = Busy::Rising { now: 60, then: 88, cpus: 1 };
    assert_eq!(
        busy_words(&server, &rising, &policy),
        "s1's apps are asked more each minute: at the CPU each request takes now, they would use 88% of its 1 \
         processor in 10 minutes, up from 60%, above 80%"
    );
}

#[test]
fn drains_no_server_while_the_pool_works_its_processors() {
    // Memory alone would drain one: each sets aside 512 of 4096 MB.
    let a = loaded("s1", 2, &[40, 40, 40], vec![steady("prj_a", cpu(120, 2), 100)]);
    let b = loaded("s2", 2, &[40, 40, 40], vec![steady("prj_b", cpu(120, 2), 100)]);
    assert_eq!(decide_now(vec![a.clone(), b.clone()], 3), Scaling::Hold(HoldReason::Steady));
    let quieter = |s: PoolServer| PoolServer {
        load: ServerLoad { cpu_ms: vec![Some(cpu(10, 2)); 15], ..s.load.clone() },
        ..s
    };
    assert_eq!(decide_now(vec![quieter(a), quieter(b)], 3), Scaling::Drain(id("s1")));
}

#[test]
fn keeps_a_quiet_server_whose_processors_the_rest_still_need() {
    // 22% of all ten processors, but s1's eight at 25% would be 110% of s2's two.
    let big = PoolServer {
        memory_total_mb: 16_384,
        ..loaded("s1", 8, &[25, 25, 25], vec![steady("prj_a", cpu(75, 8), 100)])
    };
    let small = PoolServer {
        memory_reserved_mb: 1_024,
        ..loaded("s2", 2, &[10, 10, 10], vec![steady("prj_b", cpu(30, 2), 100)])
    };
    assert_eq!(decide_now(vec![big, small], 3), Scaling::Hold(HoldReason::Steady));
}

#[test]
fn rejects_a_stale_move_once_its_target_drains_or_its_app_has_gone() {
    let decided = relieve("s2", "prj_a");
    let target = loaded("s2", 2, &[], vec![]);
    let valid =
        Pool { servers: vec![busy_one(), target.clone()], waiting_mb: 0, max_servers: 3, spreads: vec![] };
    assert!(still_valid(&decided, &valid));
    let draining = PoolServer { state: PoolState::Draining, ..target.clone() };
    assert!(!still_valid(&decided, &Pool { servers: vec![busy_one(), draining], ..valid.clone() }));
    let mut moved = busy_one();
    moved.load.apps.retain(|a| a.project != project("prj_a"));
    assert!(!still_valid(&decided, &Pool { servers: vec![moved, target.clone()], ..valid.clone() }));
    let full = PoolServer { memory_reserved_mb: 3_800, ..target };
    assert!(!still_valid(&decided, &Pool { servers: vec![busy_one(), full], ..valid }));
}

fn any_load() -> impl Strategy<Value = PoolServer> {
    let one = (0..3u8, 0..400_000u64, prop::collection::vec(0..2_000u64, 15), any::<bool>(), any::<bool>());
    let apps = prop::collection::vec(one, 0..4);
    let state = 0..3u8;
    let server = (state, 1..3u32, prop::collection::vec(0..130u64, 15), apps, 512..8192u64, any::<bool>());
    (server, any::<bool>()).prop_map(|((state, cpus, percents, apps, total, edge), takes_spreads)| {
        let apps: Vec<_> = apps
            .into_iter()
            .map(|(p, cpu_ms, requests, movable, may_spread)| {
                let mut app = app(&format!("prj_{p}"), cpu_ms, requests.clone(), requests);
                app.movable = movable;
                app.may_spread = may_spread;
                app
            })
            .collect();
        let reserved = (512 * u64::try_from(apps.len()).unwrap()).min(total);
        let mut server = loaded("s0", cpus, &percents, apps);
        server.state = [PoolState::Provisioning, PoolState::Active, PoolState::Draining][usize::from(state)];
        PoolServer { memory_total_mb: total, memory_reserved_mb: reserved, edge, takes_spreads, ..server }
    })
}

proptest! {
    /// Busy servers and quiet ones included, the policy never proposes what the apply-time check would refuse.
    #[test]
    fn every_decision_on_a_loaded_pool_is_valid_on_it(
        servers in prop::collection::vec(any_load(), 1..5),
        max_servers in 1..6u32,
        cooled in any::<bool>(),
    ) {
        let servers: Vec<PoolServer> = servers
            .into_iter()
            .enumerate()
            .map(|(i, s)| PoolServer { id: id(&format!("s{i}")), ..s })
            .collect();
        let pool = Pool { servers, waiting_mb: 0, max_servers, spreads: vec![] };
        let last = if cooled { None } else { Some(NOW) };
        let decision = decide(&ScalingPolicy::default(), &pool, last, NOW);
        prop_assert!(still_valid(&decision, &pool), "{decision:?} on {pool:?}");
    }
}
