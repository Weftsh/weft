//! Freezing an idle app and waking it, as the router sees one app (decision 0017). The router decides when
//! an app is idle and holds requests while it is frozen or waking; the agent stops and starts it. The table
//! is mirrored by `specs/tla/FreezeWake.tla`, which checks the handshake between the two.

use std::time::Duration;

use crate::time::Timestamp;

/// What the router does with a request for the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppMode {
    /// The router has not heard from the agent since it started: it does not know what is frozen yet.
    Starting,
    /// Requests go to the app.
    Open,
    /// The app is stopped, or being stopped: requests are held until it is woken.
    Frozen,
    /// The agent is starting the app: requests are held.
    Waking,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModeEvent {
    /// The agent answered the router's hello, and the app is not frozen.
    Hello,
    /// The agent answered the router's hello, and the app is frozen.
    HelloFrozen,
    /// Nothing in flight, nothing held, and idle past its limit: the router asks for it to be frozen.
    Idle,
    /// A request is held for a frozen app whose freeze was answered: the router asks for it to be woken.
    Wake,
    /// The agent started it.
    Woken,
    /// The agent could not start it: what was held gets a retryable error.
    WakeFailed,
    /// The router restarted, knowing nothing.
    Restart,
}

use AppMode as M;
use ModeEvent as E;

/// Every allowed change of mode, and nothing else.
pub const MODE_TRANSITIONS: &[(AppMode, ModeEvent, AppMode)] = &[
    (M::Starting, E::Hello, M::Open),
    (M::Starting, E::HelloFrozen, M::Frozen),
    (M::Open, E::Idle, M::Frozen),
    (M::Frozen, E::Wake, M::Waking),
    (M::Waking, E::Woken, M::Open),
    (M::Waking, E::WakeFailed, M::Frozen),
    (M::Starting, E::Restart, M::Starting),
    (M::Open, E::Restart, M::Starting),
    (M::Frozen, E::Restart, M::Starting),
    (M::Waking, E::Restart, M::Starting),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("an app cannot go from {from:?} on {event:?}")]
pub struct IllegalModeChange {
    pub from: AppMode,
    pub event: ModeEvent,
}

pub fn next_mode(from: AppMode, event: ModeEvent) -> Result<AppMode, IllegalModeChange> {
    MODE_TRANSITIONS
        .iter()
        .find(|(f, e, _)| *f == from && *e == event)
        .map(|(_, _, to)| *to)
        .ok_or(IllegalModeChange { from, event })
}

impl AppMode {
    pub const ALL: [Self; 4] = [M::Starting, M::Open, M::Frozen, M::Waking];

    /// As the model names it.
    pub const fn as_str(self) -> &'static str {
        match self {
            M::Starting => "starting",
            M::Open => "open",
            M::Frozen => "frozen",
            M::Waking => "waking",
        }
    }
}

impl ModeEvent {
    pub const fn as_str(self) -> &'static str {
        match self {
            E::Hello => "Hello",
            E::HelloFrozen => "HelloFrozen",
            E::Idle => "Idle",
            E::Wake => "Wake",
            E::Woken => "Woken",
            E::WakeFailed => "WakeFailed",
            E::Restart => "Restart",
        }
    }
}

/// When an app is idle enough to freeze: open, nothing in flight or held, and no request for
/// `freeze_after`. An app with no limit (production, by default) never freezes.
pub fn should_freeze(
    mode: AppMode,
    in_flight: usize,
    held: usize,
    last_request: Timestamp,
    now: Timestamp,
    freeze_after: Option<Duration>,
) -> bool {
    mode == M::Open
        && in_flight == 0
        && held == 0
        && freeze_after.is_some_and(|limit| now.since(last_request) >= limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frozen_app_wakes_only_through_waking() {
        assert_eq!(next_mode(M::Frozen, E::Wake), Ok(M::Waking));
        assert_eq!(next_mode(M::Waking, E::Woken), Ok(M::Open));
        assert!(next_mode(M::Frozen, E::Woken).is_err(), "no request reaches a frozen app");
        assert!(next_mode(M::Waking, E::Idle).is_err(), "a waking app is not frozen under its requests");
        assert!(
            next_mode(M::Starting, E::Wake).is_err(),
            "nothing is woken before the agent says what is frozen"
        );
    }

    #[test]
    fn freezes_only_an_idle_app_with_a_limit() {
        let (then, now) = (Timestamp::from_millis(0), Timestamp::from_millis(900_000));
        let (limit, ms) = (Some(Duration::from_secs(900)), Some(Duration::from_millis(1)));
        assert!(should_freeze(M::Open, 0, 0, then, now, limit));
        assert!(!should_freeze(M::Open, 0, 0, then, now, Some(Duration::from_millis(900_001))), "too soon");
        assert!(!should_freeze(M::Open, 1, 0, then, now, ms), "a request is in flight");
        assert!(!should_freeze(M::Open, 0, 1, then, now, ms), "a request is held");
        assert!(!should_freeze(M::Open, 0, 0, then, now, None), "production stays on");
        assert!(!should_freeze(M::Waking, 0, 0, then, now, ms));
    }
}

#[cfg(test)]
#[path = "wake_conformance.rs"]
mod conformance;

#[cfg(test)]
#[path = "wake_conformance.rs"]
mod conformance;
