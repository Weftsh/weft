//! Time as the domain sees it: instants handed in by a `Clock` port, never read from the system here.

use std::time::Duration;

/// How far a server's clock may be ahead of the control plane's and be believed.
pub const CLOCK_AHEAD: Duration = Duration::from_secs(5 * 60);

/// Milliseconds since the Unix epoch, and a plain number of them on the wire.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct Timestamp(u64);

impl Timestamp {
    pub const fn from_millis(millis: u64) -> Self {
        Self(millis)
    }

    pub const fn as_millis(self) -> u64 {
        self.0
    }

    /// `self + duration`, saturating at the far future rather than wrapping.
    pub fn plus(self, duration: Duration) -> Self {
        let millis = u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
        Self(self.0.saturating_add(millis))
    }

    /// `self - duration`, saturating at the epoch rather than wrapping.
    pub fn minus(self, duration: Duration) -> Self {
        let millis = u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
        Self(self.0.saturating_sub(millis))
    }

    /// How long after `earlier` this is; zero if `earlier` is later.
    pub fn since(self, earlier: Self) -> Duration {
        Duration::from_millis(self.0.saturating_sub(earlier.0))
    }

    /// When something a server reports at `now` happened, by the `millis` its own clock said: taken at its word up to
    /// `CLOCK_AHEAD` ahead, and `now` past that, since nothing it reports has yet to happen.
    pub fn told(millis: u64, now: Self) -> Self {
        if millis > now.plus(CLOCK_AHEAD).0 { now } else { Self(millis) }
    }

    /// `2026-12-02T14:03:05.123Z`: ISO 8601 in UTC, to the millisecond (the proleptic Gregorian calendar).
    pub fn iso8601(self) -> String {
        let (days, rest) = (self.0 / 86_400_000, self.0 % 86_400_000);
        // Days since 1970-01-01 to a civil date: Howard Hinnant's algorithm, for non-negative days.
        let z = days + 719_468;
        let era = z / 146_097;
        let doe = z % 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + u64::from(month <= 2);
        let (hours, minutes, seconds, ms) =
            (rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60, rest % 1000);
        format!("{year:04}-{month:02}-{day:02}T{hours:02}:{minutes:02}:{seconds:02}.{ms:03}Z")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_and_measures_without_overflowing() {
        let t = Timestamp::from_millis(1_000);
        assert_eq!(t.plus(Duration::from_secs(2)).as_millis(), 3_000);
        assert_eq!(Timestamp::from_millis(u64::MAX).plus(Duration::from_secs(1)).as_millis(), u64::MAX);
        assert_eq!(t.since(Timestamp::from_millis(400)), Duration::from_millis(600));
        assert_eq!(t.since(Timestamp::from_millis(4_000)), Duration::ZERO);
        assert_eq!(t.minus(Duration::from_millis(400)).as_millis(), 600);
        assert_eq!(t.minus(Duration::from_secs(2)).as_millis(), 0);
    }

    #[test]
    fn believes_a_servers_clock_a_few_minutes_ahead_and_no_further() {
        let now = Timestamp::from_millis(1_796_220_185_123);
        let told = |ms| Timestamp::told(ms, now);
        let ahead = now.plus(CLOCK_AHEAD);
        assert_eq!((told(ahead.as_millis()), told(ahead.as_millis() + 1)), (ahead, now));
        assert_eq!(
            (told(u64::MAX), told(0)),
            (now, Timestamp::from_millis(0)),
            "a line may be told of long after"
        );
    }

    #[test]
    fn writes_itself_as_iso_8601() {
        assert_eq!(Timestamp::from_millis(0).iso8601(), "1970-01-01T00:00:00.000Z");
        assert_eq!(Timestamp::from_millis(951_782_400_000).iso8601(), "2000-02-29T00:00:00.000Z");
        assert_eq!(Timestamp::from_millis(1_796_220_185_123).iso8601(), "2026-12-02T14:03:05.123Z");
    }
}
