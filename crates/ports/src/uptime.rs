//! Where the control plane keeps each production's uptime checks (decision 0055, `specs/tla/Uptime.tla`): the
//! minutes claimed, the checks made, where production stands and its outages.

use std::future::Future;

use weft_domain::{Check, Found, Outage, ProjectId, UptimeChange, UptimeStanding};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UptimeStoreError {
    #[error("uptime checks are unavailable: {0}")]
    Unavailable(String),
}

/// What is kept of a project's uptime.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UptimeRecord {
    /// None before its first check.
    pub standing: Option<UptimeStanding>,
    /// The checks made from the minute asked for on, ordered by minute.
    pub checks: Vec<Check>,
    /// The outages kept, ordered by when they started; the last may still be open.
    pub outages: Vec<Outage>,
}

/// Each project's checks, one a minute however many control planes make them.
///
/// - `claim` is one atomic insert-if-absent: of any number of claims of the same project and minute, exactly one
///   is `true`. A minute claimed and never recorded (its control plane stopped) is no check.
/// - `record` keeps `check` and applies it to the project's standing in one compare-and-set
///   (`UptimeStanding::apply`), returning the change it made: a change to down opens an outage, a change to up
///   closes the open one. A check for a minute no newer than the newest applied is kept and changes nothing; a
///   minute keeps the first check recorded for it. It then forgets checks and claims from more than
///   `KEPT_UPTIME_CHECKS` before `check.at`, and outages that ended more than `KEPT_OUTAGES` before it.
/// - `read` returns the standing, the checks from minute `since` on (`since` included) and every outage kept.
pub trait UptimeStore: Send + Sync {
    fn claim(
        &self,
        project: &ProjectId,
        minute: u64,
    ) -> impl Future<Output = Result<bool, UptimeStoreError>> + Send;

    fn record(
        &self,
        project: &ProjectId,
        check: Check,
    ) -> impl Future<Output = Result<Option<UptimeChange>, UptimeStoreError>> + Send;

    fn read(
        &self,
        project: &ProjectId,
        since: u64,
    ) -> impl Future<Output = Result<UptimeRecord, UptimeStoreError>> + Send;
}

/// Checks production at a URL, from outside, as a visitor's browser reaches it (decision 0055): a `GET` with
/// `UPTIME_USER_AGENT`, following no redirect, reading only the answer's head, within `CHECK_TIMEOUT`.
pub trait UptimeProbe: Send + Sync {
    fn check(&self, url: &str) -> impl Future<Output = Found> + Send;
}
