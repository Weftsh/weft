use proptest::prelude::*;

use super::*;

fn server(id: &str, state: PoolState, total: u64, reserved: u64, apps: u32) -> PoolServer {
    PoolServer {
        id: ServerId::parse(id).unwrap(),
        state,
        memory_total_mb: total,
        memory_reserved_mb: reserved,
        apps,
    }
}

fn pool(servers: Vec<PoolServer>, waiting_mb: u64, max_servers: u32) -> Pool {
    Pool { servers, waiting_mb, max_servers }
}

fn id(s: &str) -> ServerId {
    ServerId::parse(s).unwrap()
}

const NOW: Timestamp = Timestamp::from_millis(10_000_000);

fn decide_now(pool: &Pool) -> Scaling {
    decide(&ScalingPolicy::default(), pool, None, NOW)
}

use PoolState::{Active, Draining, Provisioning};

#[test]
fn scales_out_when_an_app_fits_nowhere() {
    assert_eq!(decide_now(&pool(vec![server("s1", Active, 4096, 1000, 2)], 512, 3)), Scaling::ScaleOut);
}

#[test]
fn scales_out_before_the_pool_is_full() {
    assert_eq!(decide_now(&pool(vec![server("s1", Active, 1000, 850, 5)], 0, 3)), Scaling::ScaleOut);
}

#[test]
fn holds_at_the_limit_and_keeps_serving() {
    let full = pool(vec![server("s1", Active, 1000, 990, 9), server("s2", Active, 1000, 990, 9)], 256, 2);
    assert_eq!(decide_now(&full), Scaling::Hold(HoldReason::AtMaxServers));
}

#[test]
fn waits_for_a_booting_server_before_deciding_again() {
    let booting = pool(vec![server("s1", Active, 1000, 990, 9), server("s2", Provisioning, 0, 0, 0)], 512, 5);
    assert_eq!(decide_now(&booting), Scaling::Hold(HoldReason::ServerBooting));
}

#[test]
fn cools_down_between_actions() {
    let busy = pool(vec![server("s1", Active, 1000, 900, 9)], 0, 5);
    let just_now = Some(NOW.plus(Duration::ZERO));
    assert_eq!(
        decide(&ScalingPolicy::default(), &busy, just_now, NOW),
        Scaling::Hold(HoldReason::CoolingDown)
    );
    let long_ago = Some(Timestamp::from_millis(0));
    assert_eq!(decide(&ScalingPolicy::default(), &busy, long_ago, NOW), Scaling::ScaleOut);
}

#[test]
fn puts_a_draining_server_back_to_work_before_creating_one() {
    let p = pool(vec![server("s1", Active, 1000, 950, 9), server("s2", Draining, 1000, 100, 1)], 0, 5);
    assert_eq!(decide_now(&p), Scaling::Undrain(id("s2")));
}

#[test]
fn drains_the_lightest_server_when_the_others_can_take_its_apps() {
    let quiet = pool(vec![server("s1", Active, 4000, 900, 3), server("s2", Active, 4000, 100, 1)], 0, 5);
    assert_eq!(decide_now(&quiet), Scaling::Drain(id("s2")));
}

#[test]
fn keeps_a_quiet_server_whose_room_the_rest_still_needs() {
    // 10% used overall, but without the big empty server the small one would be 90% full.
    let p = pool(vec![server("s1", Active, 8000, 0, 0), server("s2", Active, 1000, 900, 6)], 0, 5);
    assert_eq!(decide_now(&p), Scaling::Hold(HoldReason::Steady));
}

#[test]
fn never_drains_the_last_active_server() {
    assert_eq!(
        decide_now(&pool(vec![server("s1", Active, 4000, 0, 0)], 0, 5)),
        Scaling::Hold(HoldReason::Steady)
    );
}

#[test]
fn destroys_a_draining_server_once_it_is_empty() {
    let p = pool(vec![server("s1", Active, 4000, 100, 1), server("s2", Draining, 4000, 0, 0)], 0, 5);
    assert_eq!(decide_now(&p), Scaling::Destroy(id("s2")));
}

#[test]
fn rejects_a_stale_destroy_once_the_server_has_an_app_again() {
    let decided = Scaling::Destroy(id("s2"));
    let now = pool(vec![server("s1", Active, 4000, 100, 1), server("s2", Active, 4000, 200, 1)], 0, 5);
    assert!(!still_valid(&decided, &now));
}

#[test]
fn rejects_a_stale_scale_out_once_another_instance_reached_the_limit() {
    let now = pool(vec![server("s1", Active, 1000, 900, 9), server("s2", Provisioning, 0, 0, 0)], 0, 2);
    assert!(!still_valid(&Scaling::ScaleOut, &now));
}

fn any_pool() -> impl Strategy<Value = Pool> {
    let one = (0..3u8, 0..4096u64, 0..4096u64, 0..4u32);
    (prop::collection::vec(one, 0..5), 0..1024u64, 1..6u32).prop_map(|(specs, waiting_mb, max_servers)| {
        let servers = specs
            .into_iter()
            .enumerate()
            .map(|(i, (state, total, reserved, apps))| {
                let state = [Provisioning, Active, Draining][usize::from(state)];
                server(&format!("s{i}"), state, total, reserved.min(total), apps)
            })
            .collect();
        pool(servers, waiting_mb, max_servers)
    })
}

proptest! {
    /// Whatever the pool looks like, the policy never proposes something the apply-time check would refuse:
    /// never past the limit, never destroying a server with an app, never draining the last active one.
    #[test]
    fn every_decision_is_valid_on_the_pool_it_was_made_from(pool in any_pool(), cooled in any::<bool>()) {
        let last = if cooled { None } else { Some(NOW) };
        let decision = decide(&ScalingPolicy::default(), &pool, last, NOW);
        prop_assert!(still_valid(&decision, &pool), "{decision:?} on {pool:?}");
    }
}
