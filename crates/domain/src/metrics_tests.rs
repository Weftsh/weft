use proptest::prelude::*;

use super::*;

#[test]
fn counts_answers_by_status_class() {
    let mut minute = MinuteTotals::default();
    for status in [101, 200, 204, 301, 304, 404, 403, 500, 503, 599] {
        minute.count(status);
    }
    assert_eq!(
        (minute.requests, minute.ok, minute.redirects, minute.client_errors, minute.server_errors),
        (10, 3, 2, 2, 3)
    );
}

#[test]
fn reads_the_median_and_the_95th_of_what_it_recorded() {
    let mut latencies = Latencies::default();
    for micros in 1..=100 {
        latencies.record(micros * 1000);
    }
    let (p50, p95) = (latencies.quantile(50), latencies.quantile(95));
    assert!((48_500..=51_500).contains(&p50), "p50 was {p50}");
    assert!((92_000..=98_000).contains(&p95), "p95 was {p95}");
}

#[test]
fn reads_nothing_from_nothing() {
    assert_eq!(Latencies::default().quantile(95), 0);
}

#[test]
fn keeps_small_latencies_exact() {
    let mut latencies = Latencies::default();
    for micros in [3, 3, 3, 9] {
        latencies.record(micros);
    }
    assert_eq!((latencies.quantile(50), latencies.quantile(100)), (3, 9));
}

#[test]
fn adds_two_minutes_counts_and_resources_and_keeps_the_slower_latency() {
    let a = MinuteTotals {
        requests: 3,
        ok: 2,
        server_errors: 1,
        p50_us: 900,
        p95_us: 4_000,
        bytes_out: 10,
        cpu_ms: Some(5),
        memory_mb: Some(40),
        fullest: Some(Fullness { used_mb: 200, limit_mb: 512 }),
        ..MinuteTotals::default()
    };
    let b = MinuteTotals { requests: 1, ok: 1, p50_us: 1_200, p95_us: 1_200, bytes_out: 2, ..a };
    let b = MinuteTotals { cpu_ms: None, memory_mb: Some(60), server_errors: 0, ..b };
    let sum = a.plus(b);
    assert_eq!((sum.requests, sum.ok, sum.server_errors, sum.bytes_out), (4, 3, 1, 12));
    assert_eq!((sum.p50_us, sum.p95_us), (1_200, 4_000));
    assert_eq!((sum.cpu_ms, sum.memory_mb), (Some(5), Some(100)));
}

#[test]
fn the_fullest_of_two_is_the_one_nearest_its_own_limit_not_the_one_that_holds_most() {
    let of = |used_mb, limit_mb| Some(Fullness { used_mb, limit_mb });
    let (production, preview) = (of(200, 512), of(150, 256));
    assert_eq!(Fullness::fuller(production, preview), preview);
    assert_eq!(Fullness::fuller(preview, production), preview);
    assert_eq!(
        Fullness::fuller(None, production),
        production,
        "one that could not be measured is not a zero"
    );
    assert_eq!(Fullness::fuller(None, None), None);
    let (a, b) = (
        MinuteTotals { fullest: production, ..MinuteTotals::default() },
        MinuteTotals { fullest: preview, ..MinuteTotals::default() },
    );
    assert_eq!(a.plus(b).fullest, preview);
}

proptest! {
    #[test]
    fn a_quantile_is_within_a_thirty_second_of_the_value_at_its_rank(
        values in prop::collection::vec(0_u64..10_000_000_000, 1..200),
        percent in 1_u64..=100,
    ) {
        let mut latencies = Latencies::default();
        for value in &values {
            latencies.record(*value);
        }
        let mut sorted = values.clone();
        sorted.sort_unstable();
        let rank = usize::try_from((values.len() as u64 * percent).div_ceil(100).max(1)).unwrap();
        let truth = sorted[rank - 1];
        let read = latencies.quantile(percent);
        let off = read.abs_diff(truth);
        prop_assert!(off * 32 <= truth, "read {read} for {truth}");
    }
}

#[test]
fn minutes_kept_apart_and_merged_read_as_if_counted_at_once() {
    let (mut whole, mut first, mut second) =
        (Latencies::default(), Latencies::default(), Latencies::default());
    for micros in 1..=200_u64 {
        whole.record(micros * 997);
        if micros % 3 == 0 { first.record(micros * 997) } else { second.record(micros * 997) }
    }
    let written = serde_json::to_string(&first).unwrap();
    let mut read: Latencies = serde_json::from_str(&written).unwrap();
    assert_eq!(read, first);
    read.merge(&second);
    assert_eq!(read, whole);
    assert_eq!((read.total(), read.quantile(95)), (200, whole.quantile(95)));
}
