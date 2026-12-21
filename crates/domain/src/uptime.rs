//! Uptime checks of a project's production (decision 0055, `specs/tla/Uptime.tla`): what one check found, and
//! how each moves the project's standing. Production is down once `DOWN_AFTER` checks in a row fail and up again
//! once one succeeds; each change is told once. A check for a minute no newer than the newest one applied changes
//! nothing, so a late success never says production is up after newer checks found it down.

use std::time::Duration;

use crate::time::Timestamp;

/// Failed checks in a row that make production down in the standing and activity log: one lost packet is not
/// an outage. Mail waits for the team's (or project's) downtime delay (decision 0197).
pub const DOWN_AFTER: u32 = 2;
/// How long a check waits for the head of an answer.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
/// The user agent every check sends, by which the router knows not to wake a frozen app for it.
pub const UPTIME_USER_AGENT: &str = "Weft-Uptime/1";
/// How long checks are kept: a day, as metrics.
pub const KEPT_UPTIME_CHECKS: Duration = Duration::from_secs(24 * 3600);
/// How long outages are kept, counted from when they ended.
pub const KEPT_OUTAGES: Duration = Duration::from_secs(30 * 24 * 3600);
/// A check is made once a minute; minutes start at multiples of this, in milliseconds since the epoch.
pub const CHECK_MINUTE_MS: u64 = 60_000;

/// The minute a check made at `at` is for: when that minute began.
pub const fn check_minute(at: Timestamp) -> u64 {
    let millis = at.as_millis();
    millis - millis % CHECK_MINUTE_MS
}

/// What one check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// An answer's head arrived, with this status, this many milliseconds after the request began.
    Answered { status: u16, took_ms: u64 },
    /// No answer: none in time, a refused connection, a name that does not resolve, a TLS failure.
    Failed { why: String, took_ms: u64 },
}

impl Found {
    /// Up is any answer under 500: a page, a redirect, a sign-in, a 404.
    pub fn is_up(&self) -> bool {
        matches!(self, Self::Answered { status, .. } if *status < 500)
    }

    /// What it found, in a few words: `502`, or why no answer came.
    pub fn reason(&self) -> String {
        match self {
            Self::Answered { status, .. } => status.to_string(),
            Self::Failed { why, .. } => why.clone(),
        }
    }

    pub fn took_ms(&self) -> u64 {
        match self {
            Self::Answered { took_ms, .. } | Self::Failed { took_ms, .. } => *took_ms,
        }
    }
}

/// One check of production, for one minute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// The minute it was made for (`check_minute`).
    pub minute: u64,
    /// When it was made.
    pub at: Timestamp,
    pub found: Found,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UptimeStatus {
    Up,
    Down,
}

impl UptimeStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
        }
    }
}

/// Where a project's production stands, as the store holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UptimeStanding {
    pub status: UptimeStatus,
    /// Since when: the first check of all, the check that found it up again, or the first of the failed checks in
    /// a row that made it down.
    pub since: Timestamp,
    /// Failed checks in a row, up to the newest applied.
    pub fails: u32,
    /// When the first of those failed checks was made; none while the newest succeeded.
    pub failing_since: Option<Timestamp>,
    /// The newest minute applied.
    pub last_minute: u64,
    /// Whether production has answered at least once: until it has, down/up changes stay in the log and are not
    /// mailed (decision 0197).
    pub ever_healthy: bool,
}

/// A change of standing, told once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UptimeChange {
    /// Down since the first of the failed checks; `reason` is what the newest found.
    Down { since: Timestamp, at: Timestamp, reason: String },
    /// Back up at `at`, after being down for `down_for`.
    Up { at: Timestamp, down_for: Duration },
}

/// A check applied: the standing it leaves, and the change it makes, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    pub standing: UptimeStanding,
    pub change: Option<UptimeChange>,
}

impl UptimeStanding {
    /// `check` applied to `prior` (none before a project's first check), or nothing if it is for a minute no newer
    /// than the newest one applied. Before any check, production counts as up.
    pub fn apply(prior: Option<&Self>, check: &Check) -> Option<Applied> {
        let prior = match prior {
            Some(prior) if check.minute <= prior.last_minute => return None,
            Some(prior) => prior.clone(),
            None => Self {
                status: UptimeStatus::Up,
                since: check.at,
                fails: 0,
                failing_since: None,
                last_minute: 0,
                ever_healthy: false,
            },
        };
        Some(if check.found.is_up() { prior.answered(check) } else { prior.failed(check) })
    }

    fn answered(self, check: &Check) -> Applied {
        let came_back = self.status == UptimeStatus::Down;
        Applied {
            standing: Self {
                status: UptimeStatus::Up,
                since: if came_back { check.at } else { self.since },
                fails: 0,
                failing_since: None,
                last_minute: check.minute,
                ever_healthy: true,
            },
            change: came_back
                .then(|| UptimeChange::Up { at: check.at, down_for: check.at.since(self.since) }),
        }
    }

    fn failed(self, check: &Check) -> Applied {
        let fails = self.fails.saturating_add(1);
        let failing_since = self.failing_since.unwrap_or(check.at);
        let goes_down = self.status == UptimeStatus::Up && fails >= DOWN_AFTER;
        Applied {
            standing: Self {
                status: if goes_down { UptimeStatus::Down } else { self.status },
                since: if goes_down { failing_since } else { self.since },
                fails,
                failing_since: Some(failing_since),
                last_minute: check.minute,
                ever_healthy: self.ever_healthy,
            },
            change: goes_down.then(|| UptimeChange::Down {
                since: failing_since,
                at: check.at,
                reason: check.found.reason(),
            }),
        }
    }
}

/// An outage: from the first failed check of those that made production down, to the check that found it up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outage {
    pub started: Timestamp,
    /// None while it lasts.
    pub ended: Option<Timestamp>,
    /// What the check that made it down found.
    pub reason: String,
}

/// How many of `checks` found production up, and how many there were.
pub fn answered<'a>(checks: impl IntoIterator<Item = &'a Check>) -> (usize, usize) {
    checks.into_iter().fold((0, 0), |(up, all), check| (up + usize::from(check.found.is_up()), all + 1))
}

/// A duration in whole minutes, as an alert says it: "1 minute", "4 minutes", at least one.
pub fn in_minutes(duration: Duration) -> String {
    let minutes = (duration.as_secs() / 60).max(1);
    if minutes == 1 { "1 minute".to_owned() } else { format!("{minutes} minutes") }
}

#[cfg(test)]
#[path = "uptime_tests.rs"]
mod tests;
