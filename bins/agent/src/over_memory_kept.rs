//! How often each app here went over its memory in the last 24 hours, when it last did and the limit it was held to
//! then: what this server says of it to the control plane (`app_states`), and the next agent here goes on from
//! (`remembered`). It is counted by the hour, so an app that is stopped all day takes no more room than one stopped once
//! an hour, and a stop may count for up to an hour too long.

use std::collections::BTreeMap;
use std::sync::{MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use weft_domain::{OVER_MEMORY_TOLD, OverMemory, Timestamp};

const HOUR_MS: u64 = 60 * 60 * 1000;
const HOURS_TOLD: u64 = OVER_MEMORY_TOLD.as_secs() / 3600;

/// The stops of each app, by its `<project>/<revision>`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Kept(BTreeMap<String, Stops>);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Stops {
    last: Timestamp,
    /// The limit it was held to then.
    limit_mb: u64,
    /// How many there were in each hour since the Unix epoch that had any.
    by_hour: BTreeMap<u64, u64>,
}

impl Stops {
    /// Whether the last one is told at `now`. One further ahead than that is of a clock that was wrong, and is not.
    fn told(&self, now: Timestamp) -> bool {
        now.since(self.last).max(self.last.since(now)) < OVER_MEMORY_TOLD
    }
}

/// Whether a stop in `hour` still counts at `now`.
fn counts(hour: u64, now: Timestamp) -> bool {
    hour_of(now).abs_diff(hour) <= HOURS_TOLD
}

fn hour_of(at: Timestamp) -> u64 {
    at.as_millis() / HOUR_MS
}

impl Kept {
    /// A process of `app`, held to `limit_mb`, went over its memory at `now`.
    fn count(&mut self, app: String, limit_mb: u64, now: Timestamp) {
        let stops =
            self.0.entry(app).or_insert_with(|| Stops { last: now, limit_mb, by_hour: BTreeMap::new() });
        (stops.last, stops.limit_mb) = (now, limit_mb);
        *stops.by_hour.entry(hour_of(now)).or_default() += 1;
    }

    /// What is said of `app` at `now`; nothing 24 hours after it last happened.
    fn said(&self, app: &str, now: Timestamp) -> Option<OverMemory> {
        let stops = self.0.get(app).filter(|stops| stops.told(now))?;
        let times =
            stops.by_hour.iter().filter(|(hour, _)| counts(**hour, now)).map(|(_, times)| times).sum();
        Some(OverMemory { last: stops.last, limit_mb: stops.limit_mb, times })
    }

    /// Drops what is said no more at `now`. Whether there was any.
    fn forget_old(&mut self, now: Timestamp) -> bool {
        let hours = |kept: &Self| kept.0.values().map(|stops| stops.by_hour.len()).sum::<usize>();
        let before = hours(self);
        self.0.retain(|_, stops| {
            stops.by_hour.retain(|hour, _| counts(*hour, now));
            stops.told(now)
        });
        hours(self) != before
    }
}

impl super::Apps {
    pub(super) fn went_over(&self) -> MutexGuard<'_, Kept> {
        self.went_over.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts that a process of `app`, held to `limit_mb`, went over its memory and is started again. It is kept at once:
    /// an agent that ends without handing over, as one killed does, would take the count with it.
    pub(super) fn count_over_memory(&self, app: String, limit_mb: u64) {
        self.went_over().count(app, limit_mb, self.now());
        self.remember();
    }

    /// Forgets, on disk too, what is said of no app any more.
    pub(super) fn forget_old_stops(&self) {
        let forgot = self.went_over().forget_old(self.now());
        if forgot {
            self.remember();
        }
    }

    /// When a process of `app` last went over its memory, and how often in the 24 hours before `now`.
    pub(crate) fn last_over_memory(&self, app: &str, now: Timestamp) -> Option<OverMemory> {
        self.went_over().said(app, now)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const APP: &str = "prj_1/rev_1";
    const MINUTE: Duration = Duration::from_secs(60);
    /// Half past an hour, so that a day before it is in the middle of one too.
    const START: Timestamp = Timestamp::from_millis(499_050 * HOUR_MS + HOUR_MS / 2);

    fn over(last: Timestamp, limit_mb: u64, times: u64) -> Option<OverMemory> {
        Some(OverMemory { last, limit_mb, times })
    }

    #[test]
    fn says_the_last_stop_with_its_limit_and_how_many_there_were_until_a_day_after_it() {
        let mut kept = Kept::default();
        assert_eq!(kept.said(APP, START), None);
        kept.count(APP.to_owned(), 512, START);
        let second = START.plus(MINUTE * 90);
        kept.count(APP.to_owned(), 256, second);
        assert_eq!(kept.said(APP, second), over(second, 256, 2));
        assert_eq!(kept.said("prj_1/rev_2", second), None, "of that app alone");

        let after = |hours: u32| second.plus(MINUTE * 60 * hours);
        assert_eq!(kept.said(APP, after(22)), over(second, 256, 2));
        assert_eq!(kept.said(APP, after(23)), over(second, 256, 1), "the first is more than a day old");
        let nearly = second.plus(OVER_MEMORY_TOLD - Duration::from_millis(1));
        assert!(kept.forget_old(nearly), "the first one's hour");
        assert!(!kept.forget_old(nearly), "nothing more to forget");
        assert_eq!(kept.said(APP, nearly), over(second, 256, 1));
        assert_eq!(kept.said(APP, after(24)), None);
        assert!(kept.forget_old(after(24)));
        assert_eq!(kept, Kept::default(), "nothing of it is kept");
    }

    #[test]
    fn an_app_stopped_once_a_minute_all_day_is_counted_to_the_hour_and_takes_no_more_room() {
        let mut kept = Kept::default();
        let mut now = START;
        let mut most = 0;
        for minute in 1..=3 * 24 * 60_u64 {
            now = now.plus(MINUTE);
            kept.count(APP.to_owned(), 128, now);
            kept.forget_old(now);
            let times = kept.said(APP, now).unwrap().times;
            let day = 24 * 60;
            assert!((minute.min(day)..=minute.min(day + 60)).contains(&times), "{times} after {minute}");
            most = most.max(serde_json::to_vec(&kept).unwrap().len());
        }
        assert!(most < 512, "{most} bytes in apps.json");
        let mut before = kept.said(APP, now).unwrap().times;
        for _ in 1..24 {
            now = now.plus(MINUTE * 60);
            let times = kept.said(APP, now).unwrap().times;
            assert!(times < before, "{times} an hour after {before}");
            before = times;
        }
        assert_eq!(kept.said(APP, now.plus(MINUTE * 60)), None);
    }

    #[test]
    fn a_stop_from_a_clock_that_was_days_ahead_is_not_said_until_then() {
        let mut kept = Kept::default();
        kept.count(APP.to_owned(), 128, START.plus(OVER_MEMORY_TOLD * 9));
        assert_eq!(kept.said(APP, START), None);
        kept.count(APP.to_owned(), 128, START);
        assert_eq!(kept.said(APP, START), over(START, 128, 1));
        kept.count(APP.to_owned(), 128, START.plus(MINUTE));
        assert_eq!(kept.said(APP, START), over(START.plus(MINUTE), 128, 2), "a minute ahead is as good");
    }
}
