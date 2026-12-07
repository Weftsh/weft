//! What a run's answers come to: how many, by status, and how long they took at each quantile.

use std::collections::BTreeMap;
use std::time::Duration;

/// One request's answer: its status (0 when none came) and how long it took, to the end of its body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    /// Whether its body held the text the run expected (true when it expected none).
    pub expected: bool,
    pub took: Duration,
}

/// The `q` quantile of `sorted` (nearest rank): the smallest value at least `q` of them are at or under.
pub fn quantile(sorted: &[Duration], q: f64) -> Duration {
    if sorted.is_empty() {
        return Duration::ZERO;
    }
    let rank = (q * sorted.len() as f64).ceil() as usize;
    sorted.get(rank.clamp(1, sorted.len()) - 1).copied().unwrap_or_default()
}

fn ms(duration: Duration) -> f64 {
    (duration.as_secs_f64() * 1e6).round() / 1e3
}

/// The run as JSON: counts, statuses, quantiles in milliseconds and, when `every` is set, each answer's time.
pub fn summary(answers: &[Answer], every: bool) -> serde_json::Value {
    let mut took: Vec<Duration> = answers.iter().map(|a| a.took).collect();
    took.sort();
    let mut statuses = BTreeMap::new();
    for answer in answers {
        *statuses.entry(answer.status.to_string()).or_insert(0u64) += 1;
    }
    let mut out = serde_json::json!({
        "requests": answers.len(),
        "answered": answers.iter().filter(|a| (200..300).contains(&a.status)).count(),
        "expected": answers.iter().filter(|a| a.expected && (200..300).contains(&a.status)).count(),
        "statuses": statuses,
        "p50_ms": ms(quantile(&took, 0.50)),
        "p95_ms": ms(quantile(&took, 0.95)),
        "p99_ms": ms(quantile(&took, 0.99)),
        "max_ms": ms(took.last().copied().unwrap_or_default()),
    });
    if every && let Some(fields) = out.as_object_mut() {
        fields.insert("took_ms".into(), answers.iter().map(|a| ms(a.took)).collect());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn millis(values: &[u64]) -> Vec<Duration> {
        values.iter().map(|v| Duration::from_millis(*v)).collect()
    }

    #[test]
    fn a_quantile_is_the_smallest_value_that_many_are_at_or_under() {
        let sorted = millis(&(1..=100).collect::<Vec<_>>());
        assert_eq!(quantile(&sorted, 0.95), Duration::from_millis(95));
        assert_eq!(quantile(&sorted, 0.50), Duration::from_millis(50));
        assert_eq!(quantile(&sorted, 1.0), Duration::from_millis(100));
        assert_eq!(quantile(&millis(&[7]), 0.95), Duration::from_millis(7));
        assert_eq!(quantile(&millis(&[1, 2, 3]), 0.0), Duration::from_millis(1));
        assert_eq!(quantile(&[], 0.95), Duration::ZERO);
    }

    #[test]
    fn a_summary_counts_answers_by_status_and_what_they_held() {
        let answers = [
            Answer { status: 200, expected: true, took: Duration::from_micros(1500) },
            Answer { status: 200, expected: false, took: Duration::from_millis(3) },
            Answer { status: 503, expected: false, took: Duration::from_millis(9) },
            Answer { status: 0, expected: false, took: Duration::from_millis(1) },
        ];
        let summary = summary(&answers, true);
        assert_eq!(summary["requests"], 4);
        assert_eq!(summary["answered"], 2);
        assert_eq!(summary["expected"], 1);
        assert_eq!(summary["statuses"], serde_json::json!({"0": 1, "200": 2, "503": 1}));
        assert_eq!(summary["p50_ms"], 1.5);
        assert_eq!(summary["max_ms"], 9.0);
        assert_eq!(summary["took_ms"], serde_json::json!([1.5, 3.0, 9.0, 1.0]));
        assert!(super::summary(&answers, false).get("took_ms").is_none());
    }
}
