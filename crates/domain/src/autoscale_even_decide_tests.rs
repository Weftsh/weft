//! Where `decide` asks what evens servers out (decision 0246): where it would otherwise hold, steady or at the limit.

use super::tests::{app, applied, even, holding, pool};
use super::*;
use crate::autoscale::{HoldReason, PoolLimit, decide};
use crate::placement::ServerLabel;
use crate::time::Timestamp;
use EnvTarget::{Preview, Production};

const NOW: Timestamp = Timestamp::from_millis(10_000_000);

fn decided(pool: &Pool) -> Scaling {
    decide(&ScalingPolicy::default(), pool, None, NOW)
}

/// `count` productions of 512 MB, named after their server.
fn productions(server: &str, count: usize) -> Vec<AppLoad> {
    (1..=count).map(|i| app(&format!("{server}_{i}"), Production)).collect()
}

/// Two full servers that take everything and an almost empty one labelled `prod`, at the limit, while a project's previews
/// wait for room: nothing takes them but a full server.
fn previews_wait() -> Pool {
    let empty = PoolServer {
        labels: ServerLabel::parse_set("prod").unwrap(),
        ..holding("s3", 4096, productions("s3", 1))
    };
    let servers =
        vec![holding("s1", 4096, productions("s1", 8)), holding("s2", 4096, productions("s2", 8)), empty];
    Pool { waiting_mb: 256, ..pool(servers) }
}

#[test]
fn moves_a_production_to_the_empty_server_at_the_limit_which_makes_room_for_the_previews_that_wait() {
    let full = previews_wait();
    let decision = decided(&full);
    assert_eq!(decision, even("s1", "s3", "s1_1", Production));
    let after = applied(full, &decision);
    let room = after.servers.iter().filter(|s| s.takes(Preview)).map(free).max();
    assert_eq!(room, Some(512), "the previews' 256 MB fit");
}

#[test]
fn evens_out_what_would_otherwise_be_steady() {
    let uneven = pool(vec![
        holding("s1", 4096, productions("s1", 8)),
        holding("s2", 4096, productions("s2", 8)),
        holding("s3", 4096, productions("s3", 1)),
    ]);
    assert_eq!(decided(&uneven), even("s1", "s3", "s1_1", Production));
    let level =
        pool(vec![holding("s1", 4096, productions("s1", 4)), holding("s2", 4096, productions("s2", 3))]);
    assert_eq!(decided(&level), Scaling::Hold(HoldReason::Steady));
}

/// `pool` with the apps `passed` says asked already: they may not move for this now.
fn passing(mut pool: Pool, passed: impl Fn(&AppLoad) -> bool) -> Pool {
    for app in pool.servers.iter_mut().flat_map(|s| &mut s.load.apps) {
        app.passed_over = passed(app).then_some(PassedOver::Moved);
    }
    pool
}

#[test]
fn names_the_next_app_once_one_is_passed_over_and_holds_once_none_is_left() {
    let next = passing(previews_wait(), |app| app.project.as_str() == "s1_1");
    assert_eq!(decided(&next), even("s1", "s3", "s1_2", Production));
    let other_server = passing(previews_wait(), |app| app.project.as_str().starts_with("s1"));
    assert_eq!(decided(&other_server), even("s2", "s3", "s2_1", Production));
    assert_eq!(decided(&passing(previews_wait(), |_| true)), Scaling::Hold(HoldReason::AtMaxServers));
}

/// The cooldown counts from the last thing done. While an app is left to move nothing is held at the limit in it either,
/// and once none is left it is, in it or not.
#[test]
fn waits_out_the_cooldown_and_says_no_hold_while_an_app_is_left_to_move() {
    let after = |pool: &Pool, ms: u64| {
        decide(&ScalingPolicy::default(), pool, Some(Timestamp::from_millis(10_000_000 - ms)), NOW)
    };
    let full = previews_wait();
    assert_eq!(after(&full, 299_999), Scaling::Hold(HoldReason::CoolingDown));
    assert_eq!(after(&full, 300_000), even("s1", "s3", "s1_1", Production));
    assert_eq!(after(&passing(full, |_| true), 1), Scaling::Hold(HoldReason::AtMaxServers));
}

/// Whoever asked for the move. Once no app is left to, a drain of a person's or a move for memory keeps no hold
/// back, and a move the autoscaler began does: it may make the room that is short.
#[test]
fn moves_nothing_while_another_move_of_the_team_is_under_way() {
    let with = |cause, pool: Pool| Pool { under_way: vec![cause], ..pool };
    for cause in [MoveCause::Drain, MoveCause::Autoscaler, MoveCause::Memory] {
        assert_eq!(decided(&with(cause, previews_wait())), Scaling::Hold(HoldReason::Moving), "{cause:?}");
    }
    let none_left = passing(previews_wait(), |_| true);
    for cause in [MoveCause::Drain, MoveCause::Memory] {
        let left = with(cause, none_left.clone());
        assert_eq!(decided(&left), Scaling::Hold(HoldReason::AtMaxServers), "{cause:?}");
    }
    assert_eq!(decided(&with(MoveCause::Autoscaler, none_left)), Scaling::Hold(HoldReason::Moving));
}

#[test]
fn adds_a_server_below_the_limit_before_it_evens_out() {
    assert_eq!(decided(&Pool { limit: PoolLimit::of(4, 0, 0), ..previews_wait() }), Scaling::ScaleOut);
}

/// What the store is given to hold the pool against as it books the move.
#[test]
fn says_what_the_move_was_decided_on() {
    let mut looked = previews_wait();
    looked.servers.push(PoolServer { state: PoolState::Draining, ..holding("s4", 4096, vec![]) });
    looked.servers.push(PoolServer { memory_total_mb: UNKNOWN_MEMORY_MB, ..holding("s5", 1, vec![]) });
    let policy = ScalingPolicy::default();
    let now = Timestamp::from_millis(100_000_000);
    let seen = EvenSeen::of(&policy, &looked, now);
    let servers: Vec<_> = (seen.servers.iter())
        .map(|s| (s.id.as_str(), s.memory_total_mb, s.memory_reserved_mb, s.takes_productions))
        .collect();
    assert_eq!(
        servers,
        [
            ("s1", Some(4096), 4096, true),
            ("s2", Some(4096), 4096, true),
            ("s3", Some(4096), 512, true),
            ("s5", None, 0, true)
        ]
    );
    assert_eq!(seen.rested_since, Timestamp::from_millis(13_600_000), "24 hours before");
}

proptest::proptest! {
    /// The rule is asked exactly where the answer without it is to hold, steady or at the limit: anything else comes first,
    /// whatever there is to even out.
    #[test]
    fn asks_the_rule_exactly_where_it_would_hold(
        servers in super::model_tests::any_pool(),
        max_servers in 1..7_u32,
        waiting_mb in proptest::sample::select(vec![0_u64, 0, 256]),
        cooling in proptest::bool::ANY,
    ) {
        let policy = ScalingPolicy::default();
        let looked = Pool { limit: PoolLimit::of(max_servers, 0, 0), waiting_mb, ..servers };
        let last = cooling.then_some(NOW);
        let without = decide(&policy, &passing(looked.clone(), |_| true), last, NOW);
        let with = decide(&policy, &looked, last, NOW);
        let holds = matches!(without, Scaling::Hold(HoldReason::Steady | HoldReason::AtMaxServers));
        let wanted = match evening_out(&policy, &looked).filter(|_| holds) {
            Some(_) if cooling => Scaling::Hold(HoldReason::CoolingDown),
            Some(even) => even,
            None => without,
        };
        proptest::prop_assert_eq!(with, wanted);
    }
}
