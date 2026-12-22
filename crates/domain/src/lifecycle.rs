//! The app lifecycle on a customer server, as data.
//!
//! `TRANSITIONS` is mirrored 1:1 by the `Transitions` set in `specs/tla/Lifecycle.tla`, and
//! `lifecycle_conformance.rs` (a test module) fails if the two differ. Change both in the same commit, and run
//! `cargo xtask specs` to model-check the change.

use std::fmt;

/// Where an app is in its life. One app runs on at most one server at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AppState {
    /// The first build of a revision is running; nothing serves yet.
    Building,
    /// Serving requests.
    Running,
    /// No requests for the idle window; about to be frozen. A request returns it to `Running`.
    Idle,
    /// Checkpointed to the bucket (or disk), memory released. A request wakes it.
    Frozen,
    /// Being restored; requests are held at the router until it serves or the hold times out.
    Waking,
    /// Build, start or process failed. A new deploy starts again from `Building`.
    Failed,
    /// The hosted subscription lapsed: the app keeps serving, but is never frozen and cannot be deployed.
    Unmanaged,
}

/// What happened to an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LifecycleEvent {
    BuildSucceeded,
    BuildFailed,
    /// A new deploy of a failed app.
    Deployed,
    IdleTimeout,
    RequestArrived,
    /// The checkpoint is confirmed stored. Only now is the app `Frozen`.
    SnapshotStored,
    /// Restored from a valid snapshot.
    Restored,
    /// Started from its image because the snapshot was missing or stale (the spin-down fallback).
    ColdStarted,
    StartFailed,
    Crashed,
    SubscriptionLapsed,
    SubscriptionRenewed,
}

use AppState as S;
use LifecycleEvent as E;

/// Every allowed transition: (from, event, to). Deterministic: no (from, event) pair appears twice.
pub const TRANSITIONS: &[(AppState, LifecycleEvent, AppState)] = &[
    (S::Building, E::BuildSucceeded, S::Running),
    (S::Building, E::BuildFailed, S::Failed),
    (S::Failed, E::Deployed, S::Building),
    (S::Running, E::IdleTimeout, S::Idle),
    (S::Idle, E::RequestArrived, S::Running),
    (S::Idle, E::SnapshotStored, S::Frozen),
    (S::Frozen, E::RequestArrived, S::Waking),
    (S::Waking, E::Restored, S::Running),
    (S::Waking, E::ColdStarted, S::Running),
    (S::Waking, E::StartFailed, S::Failed),
    (S::Running, E::Crashed, S::Failed),
    (S::Idle, E::Crashed, S::Failed),
    (S::Unmanaged, E::Crashed, S::Failed),
    (S::Running, E::SubscriptionLapsed, S::Unmanaged),
    (S::Unmanaged, E::SubscriptionRenewed, S::Running),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("an app that is {from} cannot take `{event}`")]
pub struct IllegalTransition {
    pub from: AppState,
    pub event: LifecycleEvent,
}

/// The state after `event`, or why `event` cannot happen now.
pub fn next(from: AppState, event: LifecycleEvent) -> Result<AppState, IllegalTransition> {
    TRANSITIONS
        .iter()
        .find(|(f, e, _)| *f == from && *e == event)
        .map(|(_, _, to)| *to)
        .ok_or(IllegalTransition { from, event })
}

/// What the router does with a request for an app in each state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestHandling {
    /// Proxy it now.
    Serve,
    /// Proxy it now, and tell the agent the app is busy again (restoring locally if it was checkpointing).
    ServeAndCancelFreeze,
    /// Hold it and ask the agent to wake the app.
    HoldAndWake,
    /// Hold it; a wake is already under way.
    Hold,
    /// Answer with a retryable 503.
    Unavailable,
}

pub const fn on_request(state: AppState) -> RequestHandling {
    match state {
        S::Running | S::Unmanaged => RequestHandling::Serve,
        S::Idle => RequestHandling::ServeAndCancelFreeze,
        S::Frozen => RequestHandling::HoldAndWake,
        S::Waking => RequestHandling::Hold,
        S::Building | S::Failed => RequestHandling::Unavailable,
    }
}

impl AppState {
    pub const ALL: [Self; 7] =
        [S::Building, S::Running, S::Idle, S::Frozen, S::Waking, S::Failed, S::Unmanaged];

    /// The name used in the TLA+ spec and on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            S::Building => "Building",
            S::Running => "Running",
            S::Idle => "Idle",
            S::Frozen => "Frozen",
            S::Waking => "Waking",
            S::Failed => "Failed",
            S::Unmanaged => "Unmanaged",
        }
    }
}

impl AppState {
    /// The word every surface shows it by (decision 0097): `running`, `idle`, `frozen`.
    pub const fn word(self) -> &'static str {
        match self {
            S::Building => "building",
            S::Running => "running",
            S::Idle => "idle",
            S::Frozen => "frozen",
            S::Waking => "waking",
            S::Failed => "failed",
            S::Unmanaged => "unmanaged",
        }
    }
}

impl LifecycleEvent {
    pub const fn as_str(self) -> &'static str {
        match self {
            E::BuildSucceeded => "BuildSucceeded",
            E::BuildFailed => "BuildFailed",
            E::Deployed => "Deployed",
            E::IdleTimeout => "IdleTimeout",
            E::RequestArrived => "RequestArrived",
            E::SnapshotStored => "SnapshotStored",
            E::Restored => "Restored",
            E::ColdStarted => "ColdStarted",
            E::StartFailed => "StartFailed",
            E::Crashed => "Crashed",
            E::SubscriptionLapsed => "SubscriptionLapsed",
            E::SubscriptionRenewed => "SubscriptionRenewed",
        }
    }
}

impl fmt::Display for AppState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Display for LifecycleEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_the_freeze_and_wake_cycle() {
        let mut state = S::Building;
        for event in [E::BuildSucceeded, E::IdleTimeout, E::SnapshotStored, E::RequestArrived, E::Restored] {
            state = next(state, event).unwrap();
        }
        assert_eq!(state, S::Running);
    }

    #[test]
    fn freezes_only_after_the_snapshot_is_stored() {
        assert_eq!(
            next(S::Running, E::SnapshotStored),
            Err(IllegalTransition { from: S::Running, event: E::SnapshotStored })
        );
        assert_eq!(next(S::Idle, E::SnapshotStored), Ok(S::Frozen));
    }

    #[test]
    fn never_freezes_an_unmanaged_app() {
        assert!(next(S::Unmanaged, E::IdleTimeout).is_err());
        assert_eq!(on_request(S::Unmanaged), RequestHandling::Serve);
    }

    #[test]
    fn holds_requests_only_while_waking_or_about_to() {
        let holding: Vec<AppState> = AppState::ALL
            .into_iter()
            .filter(|s| matches!(on_request(*s), RequestHandling::Hold | RequestHandling::HoldAndWake))
            .collect();
        assert_eq!(holding, vec![S::Frozen, S::Waking]);
    }

    #[test]
    fn the_table_is_deterministic() {
        for (i, (from, event, _)) in TRANSITIONS.iter().enumerate() {
            let later = TRANSITIONS.iter().skip(i + 1).any(|(f, e, _)| f == from && e == event);
            assert!(!later, "({from}, {event}) appears twice");
        }
    }

    #[test]
    fn every_state_is_reachable_from_building() {
        let mut seen = vec![S::Building];
        let mut frontier = vec![S::Building];
        while let Some(state) = frontier.pop() {
            for (_, _, to) in TRANSITIONS.iter().filter(|(f, _, _)| *f == state) {
                if !seen.contains(to) {
                    seen.push(*to);
                    frontier.push(*to);
                }
            }
        }
        seen.sort();
        assert_eq!(seen, AppState::ALL.to_vec());
    }
}

#[cfg(test)]
#[path = "lifecycle_conformance.rs"]
mod conformance;

#[cfg(test)]
#[path = "lifecycle_conformance.rs"]
mod conformance;
