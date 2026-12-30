use std::collections::BTreeSet;

use proptest::prelude::*;

use super::*;
use crate::autoscale_load::ServerLoad;
use crate::autoscale_words::explain;
use crate::placement::ServerLabel;

fn server(id: &str, state: PoolState, total: u64, reserved: u64, apps: u32) -> PoolServer {
    PoolServer {
        id: ServerId::parse(id).unwrap(),
        state,
        removable: true,
        movable: true,
        edge: false,
        has_services: false,
        memory_total_mb: total,
        memory_reserved_mb: reserved,
        apps,
        takes_spreads: false,
        takes_memory: false,
        labels: ServerLabel::every(),
        arch: None,
        load: ServerLoad::default(),
    }
}

fn pool(servers: Vec<PoolServer>, waiting_mb: u64, max_servers: u32) -> Pool {
    Pool {
        servers,
        waiting_mb,
        waited_for: BTreeSet::new(),
        limit: PoolLimit::of(max_servers, 0, 0),
        spreads: Vec::new(),
        under_way: vec![],
        wait_for_memory: BTreeSet::new(),
    }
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
    assert_eq!(decide_now(&pool(vec![server("s1", Active, 4000, 3400, 5)], 0, 3)), Scaling::ScaleOut);
}

#[test]
fn keeps_room_for_one_more_production_app() {
    // 60% set aside, under the watermark, but no server could take another production app at once.
    let tight = pool(vec![server("s1", Active, 1000, 600, 2)], 0, 3);
    assert_eq!(decide_now(&tight), Scaling::ScaleOut);
    let roomy = pool(vec![server("s1", Active, 1200, 600, 2)], 0, 3);
    assert_eq!(decide_now(&roomy), Scaling::Hold(HoldReason::Steady));
    let why = explain(&Scaling::ScaleOut, &ScalingPolicy::default(), &tight);
    assert_eq!(
        why,
        "600 of 1000 MB is set aside on active servers (60%); no active server has room for another production \
         app (512 MB)"
    );
}

#[test]
fn drains_no_server_whose_going_would_leave_no_room_for_another_production_app() {
    // 28% set aside: s2's 512 MB would fit on s1, but leave it 420 MB, less than a production app.
    let p = pool(vec![server("s1", Active, 1700, 768, 2), server("s2", Active, 2800, 512, 1)], 0, 5);
    assert_eq!(decide_now(&p), Scaling::Hold(HoldReason::Steady));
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

/// Whatever the ids: the other would come back for nothing, while this one is emptied.
#[test]
fn puts_the_draining_server_an_app_waits_for_back_to_work_before_any_other() {
    let draining = |id| server(id, Draining, 9000, 100, 1);
    let two = pool(vec![server("s1", Active, 1000, 100, 1), draining("s2"), draining("s3")], 8000, 5);
    for (waited_for, kept) in
        [(vec![], "s2"), (vec!["s2"], "s2"), (vec!["s3"], "s3"), (vec!["s2", "s3"], "s2")]
    {
        let looked = Pool { waited_for: waited_for.into_iter().map(id).collect(), ..two.clone() };
        assert_eq!(decide_now(&looked), Scaling::Undrain(id(kept)), "{:?}", looked.waited_for);
    }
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
fn destroys_no_drained_server_the_team_connected_itself_and_carries_on() {
    let mut theirs = server("s2", Draining, 4000, 0, 0);
    theirs.removable = false;
    let busy = pool(vec![server("s1", Active, 1000, 900, 3), theirs.clone()], 0, 5);
    assert_eq!(decide_now(&busy), Scaling::ScaleOut, "a person drained it: only they remove it");
    assert!(!still_valid(&Scaling::Destroy(id("s2")), &ScalingPolicy::default(), &pool(vec![theirs], 0, 5)));
}

#[test]
fn rejects_a_stale_destroy_once_the_server_has_an_app_again() {
    let decided = Scaling::Destroy(id("s2"));
    let now = pool(vec![server("s1", Active, 4000, 100, 1), server("s2", Active, 4000, 200, 1)], 0, 5);
    assert!(!still_valid(&decided, &ScalingPolicy::default(), &now));
}

#[test]
fn rejects_a_stale_scale_out_once_another_instance_reached_the_limit() {
    let now = pool(vec![server("s1", Active, 1000, 900, 9), server("s2", Provisioning, 0, 0, 0)], 0, 2);
    assert!(!still_valid(&Scaling::ScaleOut, &ScalingPolicy::default(), &now));
}

fn any_pool() -> impl Strategy<Value = Pool> {
    let one = (0..3u8, 0..4096u64, 0..4096u64, 0..4u32, any::<bool>());
    (prop::collection::vec(one, 0..5), 0..1024u64, 1..6u32).prop_map(|(specs, waiting_mb, max_servers)| {
        let servers = specs
            .into_iter()
            .enumerate()
            .map(|(i, (state, total, reserved, apps, edge))| {
                let state = [Provisioning, Active, Draining][usize::from(state)];
                PoolServer { edge, ..server(&format!("s{i}"), state, total, reserved.min(total), apps) }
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
        prop_assert!(still_valid(&decision, &ScalingPolicy::default(), &pool), "{decision:?} on {pool:?}");
    }
}

#[test]
fn drains_no_server_whose_apps_only_their_owner_can_move() {
    let pinned = PoolServer { movable: false, ..server("s1", Active, 4096, 0, 1) };
    let other = server("s2", Active, 4096, 512, 1);
    let spare = server("s3", Active, 4096, 512, 1);
    let decided = decide_now(&pool(vec![pinned.clone(), other, spare], 0, 3));
    assert_eq!(decided, Scaling::Drain(id("s2")), "the lightest it may move off");
    let alone = pool(vec![pinned, server("s2", Active, 4096, 0, 0)], 0, 3);
    assert_eq!(decide_now(&alone), Scaling::Drain(id("s2")));
    let only = pool(
        vec![
            PoolServer { movable: false, ..server("s1", Active, 4096, 0, 1) },
            server("s2", Active, 4096, 0, 1),
        ],
        0,
        3,
    );
    assert!(
        !still_valid(&Scaling::Drain(id("s1")), &ScalingPolicy::default(), &only),
        "re-checked as it is applied"
    );
}

#[test]
fn destroys_a_drained_server_only_once_the_edge_lets_it_go() {
    let kept = PoolServer { edge: true, ..server("s1", Draining, 4096, 0, 0) };
    let two = pool(vec![kept.clone(), server("s2", Active, 4096, 512, 1)], 0, 3);
    assert_eq!(decide_now(&two), Scaling::Hold(HoldReason::Steady));
    assert!(
        !still_valid(&Scaling::Destroy(id("s1")), &ScalingPolicy::default(), &two),
        "re-checked as it is applied"
    );
    let another = pool(vec![kept, server("s3", Draining, 4096, 0, 0)], 0, 3);
    assert_eq!(decide_now(&another), Scaling::Destroy(id("s3")), "it holds up no other");
}

#[test]
fn drains_no_server_the_edge_names() {
    let holder = PoolServer { edge: true, ..server("s1", Active, 4096, 0, 0) };
    let standby = PoolServer { edge: true, ..server("s2", Active, 4096, 0, 0) };
    let third = server("s3", Active, 4096, 512, 1);
    let three = pool(vec![holder.clone(), standby.clone(), third], 0, 3);
    assert_eq!(
        decide_now(&three),
        Scaling::Drain(id("s3")),
        "the one it may remove, though not the lightest"
    );
    let two = pool(vec![holder, standby], 0, 3);
    assert_eq!(decide_now(&two), Scaling::Hold(HoldReason::Steady), "only the edge's servers are left");
    assert!(
        !still_valid(&Scaling::Drain(id("s1")), &ScalingPolicy::default(), &two),
        "re-checked as it is applied"
    );
}

#[test]
fn never_drains_a_server_the_team_connected_itself() {
    let mut theirs = server("s1", Active, 4096, 0, 0);
    theirs.removable = false;
    let ours = server("s2", Active, 4096, 0, 0);
    assert_eq!(decide_now(&pool(vec![theirs.clone(), ours], 0, 3)), Scaling::Drain(id("s2")));
    let mut also_theirs = server("s2", Active, 4096, 0, 0);
    also_theirs.removable = false;
    assert_eq!(decide_now(&pool(vec![theirs, also_theirs], 0, 3)), Scaling::Hold(HoldReason::Steady));
}

#[test]
fn says_why_with_the_figures_that_decided_it() {
    let busy = pool(vec![server("s1", Active, 1000, 850, 5)], 256, 1);
    let why = explain(&Scaling::Hold(HoldReason::AtMaxServers), &ScalingPolicy::default(), &busy);
    assert_eq!(
        why,
        "apps waiting for a server need 256 MB; 850 of 1000 MB is set aside on active servers (85%), above 80%"
    );
    let quiet = pool(vec![server("s1", Active, 4096, 0, 0), server("s2", Active, 4096, 0, 0)], 0, 3);
    let why = explain(&Scaling::Drain(id("s2")), &ScalingPolicy::default(), &quiet);
    assert_eq!(why, "0 of 8192 MB is set aside on active servers (0%), below 30%");
}

#[test]
fn adds_up_servers_that_cannot_tell_their_memory_without_overflowing() {
    let huge = |name: &str| server(name, Active, u64::MAX / 4, 512, 1);
    let many = pool(["s1", "s2", "s3", "s4", "s5", "s6"].map(huge).to_vec(), 0, 9);
    assert_eq!(decide_now(&many), Scaling::Drain(id("s1")), "a quiet pool, summed without a panic");
}

#[test]
fn says_above_the_watermark_only_when_it_is() {
    let waiting = pool(vec![server("s1", Active, 200, 0, 0)], 512, 3);
    let why = explain(&Scaling::ScaleOut, &ScalingPolicy::default(), &waiting);
    assert_eq!(why, "apps waiting for a server need 512 MB; 0 of 200 MB is set aside on active servers (0%)");
}
