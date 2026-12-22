//! A release this server was told to take and could not get (decision 0069): its host was down, what came was cut
//! short, or the disk would not hold it. It says so in its claims, which holds the release against nobody, and asks for
//! it again by itself, later each time, for as long as the control plane names it.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use weft_contracts::WentBack;

/// How long it waits after the first time, and twice as long after each one more.
const FIRST: Duration = Duration::from_secs(60);
/// The longest it waits: a rollout waits an hour for a server before it goes on without it.
const LONGEST: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Default)]
pub(crate) struct Retaking(Mutex<Option<Waiting>>);

#[derive(Debug)]
struct Waiting {
    version: String,
    why: String,
    waits: Duration,
    until: Instant,
}

impl Retaking {
    /// Notes that `version` could not be got at `now`, and why: how long this server waits before it asks again.
    pub(crate) fn could_not(&self, version: &str, why: &str, now: Instant) -> Duration {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let before = held.as_ref().filter(|last| last.version == version).map(|last| last.waits);
        let waits = before.map_or(FIRST, |before| before.saturating_mul(2).min(LONGEST));
        *held = Some(Waiting { version: version.into(), why: why.into(), waits, until: now + waits });
        waits
    }

    /// What its claims say while it waits; nothing once it asks for the release again.
    pub(crate) fn said(&self, now: Instant) -> Option<WentBack> {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let waiting = held.as_ref().filter(|waiting| now < waiting.until)?;
        Some(WentBack {
            version: waiting.version.as_str().into(),
            why: waiting.why.as_str().into(),
            unanswered: false,
            unfetched: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_again_later_each_time_and_says_why_meanwhile() {
        let (retaking, start) = (Retaking::default(), Instant::now());
        assert_eq!(retaking.said(start), None);
        let mut now = start;
        let mut waited = Vec::new();
        for _ in 0..7 {
            let waits = retaking.could_not("1.4.0", "answered 503", now);
            let said = retaking.said(now + waits - Duration::from_millis(1)).unwrap();
            assert_eq!((&*said.version, &*said.why, said.unfetched), ("1.4.0", "answered 503", true));
            now += waits;
            assert_eq!(retaking.said(now), None, "it asks again");
            waited.push(waits.as_secs() / 60);
        }
        assert_eq!(waited, [1, 2, 4, 8, 16, 30, 30], "in minutes");
        assert_eq!(retaking.could_not("1.5.0", "answered 503", now), FIRST, "another release starts afresh");
    }
}
