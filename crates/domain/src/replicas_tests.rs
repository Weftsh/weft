use proptest::prelude::*;

use super::*;

const NOW: Duration = Duration::ZERO;
const CALM: Duration = SCALE_IN_AFTER;
const T: u32 = TARGET_IN_FLIGHT;

#[test]
fn adds_replicas_at_once_when_requests_pile_up() {
    assert_eq!(replicas_for(1, 30, T, NOW, 8), ReplicaDecision { replicas: 4, short_of_room: false });
    assert_eq!(replicas_for(1, 8, T, NOW, 8).replicas, 1, "8 in flight is what one replica takes");
    assert_eq!(replicas_for(1, 9, T, NOW, 8).replicas, 2);
}

#[test]
fn removes_one_at_a_time_and_only_after_a_calm_minute() {
    assert_eq!(replicas_for(4, 0, T, NOW, 8).replicas, 4, "not before the calm has lasted");
    assert_eq!(replicas_for(4, 0, T, CALM, 8).replicas, 3);
    assert_eq!(replicas_for(1, 0, T, CALM, 8).replicas, 1, "never fewer than one");
    assert!(fewer_would_do(4, 10, T) && !fewer_would_do(2, 10, T));
}

#[test]
fn stops_at_what_the_server_fits_and_says_it_is_short_of_room() {
    assert_eq!(replicas_for(1, 100, T, NOW, 3), ReplicaDecision { replicas: 3, short_of_room: true });
    assert_eq!(replicas_for(1, 1_000, T, NOW, 50).replicas, MOST_REPLICAS);
    assert_eq!(replicas_for(5, 0, T, NOW, 2).replicas, 2, "memory that shrank takes replicas away at once");
    assert_eq!(replicas_for(1, 100, T, NOW, 0).replicas, 1, "one always runs");
}

fn answers(answered: u64, median_ms: u64, busiest_replica: u32) -> Option<Answers> {
    Some(Answers { answered, median_us: median_ms * 1_000, busiest_replica })
}

/// An app that answers in a tenth of a second alone.
fn calm() -> Learnt {
    Learnt::default().learn(answers(10, 100, 1), 1)
}

#[test]
fn learns_how_fast_an_app_answers_one_request_at_a_time() {
    assert_eq!(calm().calm, answers(10, 100, 1));
    assert_eq!(calm().target(), TARGET_IN_FLIGHT, "nothing yet says a replica takes fewer");
    assert_eq!(Learnt::default().learn(answers(9, 100, 1), 1), Learnt::default(), "nine answers are too few");
    assert_eq!(Learnt::default().learn(None, 1), Learnt::default());
}

#[test]
fn a_replica_that_answers_twice_as_slow_with_four_waiting_takes_three() {
    let learnt = calm().learn(answers(20, 400, 4), 1);
    assert_eq!(learnt.target(), 3);
    assert_eq!(
        replicas_for(1, 4, learnt.target(), NOW, 8).replicas,
        2,
        "four in flight now want two replicas"
    );
    assert_eq!(
        replicas_for(1, 4, TARGET_IN_FLIGHT, NOW, 8).replicas,
        1,
        "where concurrency alone wanted one"
    );
}

#[test]
fn answers_no_slower_than_twice_calm_or_the_floor_teach_nothing() {
    assert_eq!(calm().learn(answers(20, 199, 4), 1).target(), TARGET_IN_FLIGHT);
    let quick = Learnt::default().learn(answers(10, 5, 1), 1);
    assert_eq!(
        quick.learn(answers(20, 40, 4), 1).target(),
        TARGET_IN_FLIGHT,
        "under the floor is not slower"
    );
    assert_eq!(quick.learn(answers(20, 50, 4), 1).target(), 3);
    assert_eq!(
        Learnt::default().learn(answers(20, 900, 4), 1),
        Learnt::default(),
        "slower than what? unknown"
    );
}

#[test]
fn the_target_only_comes_down_while_replicas_are_busy() {
    let learnt = calm().learn(answers(20, 400, 4), 1).learn(answers(20, 900, 6), 2);
    assert_eq!(learnt.target(), 3, "a busier replica answering slower says nothing new");
    assert_eq!(learnt.learn(answers(20, 250, 2), 2).target(), 1, "two at once doubled its answers");
    assert_eq!(learnt.learn(answers(20, 100, 1), 2).target(), 3, "kept while several replicas run");
}

#[test]
fn one_replica_answering_one_at_a_time_forgets_what_it_learnt() {
    let learnt = calm().learn(answers(20, 400, 4), 1);
    let calmer = learnt.learn(answers(12, 80, 1), 1);
    assert_eq!(calmer.target(), TARGET_IN_FLIGHT);
    assert_eq!(calmer.calm, answers(12, 80, 1), "and keeps the newest calm speed");
}

#[test]
fn a_learnt_target_holds_replicas_in_as_well_as_out() {
    assert!(!fewer_would_do(2, 4, 3), "four in flight still want two replicas that take three each");
    assert!(fewer_would_do(2, 3, 3));
    assert_eq!(replicas_for(2, 4, 3, CALM, 8).replicas, 2);
}

proptest! {
    #[test]
    fn always_runs_between_one_and_what_fits(current in 0u32..20, peak in 0u32..500, calm in 0u64..200, fits in 0u32..20) {
        let decision = replicas_for(current, peak, T, Duration::from_secs(calm), fits);
        prop_assert!(decision.replicas >= 1);
        prop_assert!(decision.replicas <= fits.clamp(1, MOST_REPLICAS));
    }

    #[test]
    fn learns_a_target_between_one_and_eight(
        calm_ms in 0u64..1_000, answered in 0u64..50, median_ms in 0u64..5_000, busiest in 0u32..50, replicas in 0u32..9,
    ) {
        let learnt = Learnt::default().learn(answers(10, calm_ms, 1), 1).learn(answers(answered, median_ms, busiest), replicas);
        prop_assert!((1..=TARGET_IN_FLIGHT).contains(&learnt.target()));
        prop_assert!(learnt.target() == TARGET_IN_FLIGHT || learnt.target() < busiest, "lowered only below a replica seen busier");
    }

    #[test]
    fn removes_at_most_one_replica_a_turn(current in 1u32..8, peak in 0u32..500, target in 0u32..10, calm in 0u64..200) {
        let decision = replicas_for(current, peak, target, Duration::from_secs(calm), MOST_REPLICAS);
        prop_assert!(decision.replicas + 1 >= current);
    }
}
