//! That an app went over its memory, as each server serving it says, and what they say of it together. It is told for a
//! day and changes no state: an app that was started again is running.

use std::time::Duration;

use crate::time::Timestamp;

/// How long after it last happened it is told, and the time `times` counts over.
pub const OVER_MEMORY_TOLD: Duration = Duration::from_secs(24 * 60 * 60);

/// An app that went over its memory on one server, or on all that serve it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverMemory {
    pub last: Timestamp,
    /// The limit it had then.
    pub limit_mb: u64,
    /// How often in the 24 hours before its server said so.
    pub times: u64,
}

impl OverMemory {
    /// What `words` say together at `now`: the latest, with the limit it had there, and how often on all of them. One
    /// that is `OVER_MEMORY_TOLD` old says nothing.
    pub fn together(words: impl IntoIterator<Item = Self>, now: Timestamp) -> Option<Self> {
        words.into_iter().filter(|word| now.since(word.last) < OVER_MEMORY_TOLD).reduce(|one, other| {
            let latest = if (other.last, other.limit_mb) > (one.last, one.limit_mb) { other } else { one };
            Self { times: one.times.saturating_add(other.times), ..latest }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Timestamp = Timestamp::from_millis(1_796_580_000_000);

    fn ago(ago: Duration, limit_mb: u64, times: u64) -> OverMemory {
        OverMemory { last: NOW.minus(ago), limit_mb, times }
    }

    #[test]
    fn is_told_until_a_day_after_it_last_happened() {
        let nearly = ago(OVER_MEMORY_TOLD - Duration::from_millis(1), 128, 3);
        assert_eq!(OverMemory::together([nearly], NOW), Some(nearly));
        assert_eq!(OverMemory::together([ago(OVER_MEMORY_TOLD, 128, 3)], NOW), None);
        assert_eq!(OverMemory::together([], NOW), None);
    }

    #[test]
    fn of_several_servers_is_the_latest_with_its_limit_and_the_times_of_all() {
        let (early, late) = (ago(Duration::from_secs(600), 512, 2), ago(Duration::from_secs(240), 128, 3));
        let past = ago(OVER_MEMORY_TOLD, 256, 40);
        for words in [[early, late, past], [past, late, early]] {
            assert_eq!(OverMemory::together(words, NOW), Some(OverMemory { times: 5, ..late }));
        }
        let most = OverMemory { times: u64::MAX, ..early };
        assert_eq!(OverMemory::together([most, late], NOW).map(|told| told.times), Some(u64::MAX));
    }
}
