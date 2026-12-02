use proptest::prelude::*;

use super::*;

const NOW: Duration = Duration::ZERO;
const CALM: Duration = SCALE_IN_AFTER;

#[test]
fn adds_replicas_at_once_when_requests_pile_up() {
    assert_eq!(replicas_for(1, 30, NOW, 8), ReplicaDecision { replicas: 4, short_of_room: false });
    assert_eq!(replicas_for(1, 8, NOW, 8).replicas, 1, "8 in flight is what one replica takes");
    assert_eq!(replicas_for(1, 9, NOW, 8).replicas, 2);
}

#[test]
fn removes_one_at_a_time_and_only_after_a_calm_minute() {
    assert_eq!(replicas_for(4, 0, NOW, 8).replicas, 4, "not before the calm has lasted");
    assert_eq!(replicas_for(4, 0, CALM, 8).replicas, 3);
    assert_eq!(replicas_for(1, 0, CALM, 8).replicas, 1, "never fewer than one");
    assert!(fewer_would_do(4, 10) && !fewer_would_do(2, 10));
}

#[test]
fn stops_at_what_the_server_fits_and_says_it_is_short_of_room() {
    assert_eq!(replicas_for(1, 100, NOW, 3), ReplicaDecision { replicas: 3, short_of_room: true });
    assert_eq!(replicas_for(1, 1_000, NOW, 50).replicas, MOST_REPLICAS);
    assert_eq!(replicas_for(5, 0, NOW, 2).replicas, 2, "memory that shrank takes replicas away at once");
    assert_eq!(replicas_for(1, 100, NOW, 0).replicas, 1, "one always runs");
}

proptest! {
    #[test]
    fn always_runs_between_one_and_what_fits(current in 0u32..20, peak in 0u32..500, calm in 0u64..200, fits in 0u32..20) {
        let decision = replicas_for(current, peak, Duration::from_secs(calm), fits);
        prop_assert!(decision.replicas >= 1);
        prop_assert!(decision.replicas <= fits.clamp(1, MOST_REPLICAS));
    }

    #[test]
    fn removes_at_most_one_replica_a_turn(current in 1u32..8, peak in 0u32..500, calm in 0u64..200) {
        let decision = replicas_for(current, peak, Duration::from_secs(calm), MOST_REPLICAS);
        prop_assert!(decision.replicas + 1 >= current);
    }
}
