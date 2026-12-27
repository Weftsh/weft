//! Where the control plane keeps what each app did by the minute (decision 0054): one row per deployment,
//! server and minute, as its agent last sent it, for a day.

use std::future::Future;

use weft_domain::{CLOCK_AHEAD, MinuteTotals, ProjectId, Timestamp};

/// A minute in milliseconds.
pub const MINUTE_MS: u64 = 60_000;

/// How many minutes before the one the control plane's clock is in are kept: a day.
pub const KEPT_METRIC_MINUTES: u64 = 24 * 60;

/// The first and the last minute kept at `now`, by the control plane's own clock, `CLOCK_AHEAD` allowed for a
/// server's: never by the minutes themselves, which a server says, so none it makes up has the others forgotten.
pub fn kept_metric_minutes(now: Timestamp) -> std::ops::RangeInclusive<u64> {
    let minute = |at: Timestamp| at.as_millis() - at.as_millis() % MINUTE_MS;
    minute(now).saturating_sub(KEPT_METRIC_MINUTES * MINUTE_MS)..=minute(now.plus(CLOCK_AHEAD))
}

/// What one deployment did in one minute on one server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricRow {
    pub revision: String,
    pub server: String,
    /// When the minute began, in milliseconds since the Unix epoch: a multiple of `MINUTE_MS`.
    pub minute: u64,
    pub totals: MinuteTotals,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MetricStoreError {
    #[error("metrics are unavailable: {0}")]
    Unavailable(String),
}

/// A project's minutes.
///
/// - `record_projects` keeps each row for the project beside it, in place of any kept for the same project, revision,
///   server and minute (an agent sends the minute in progress again as it grows), the later of two among `rows`. Then it
///   forgets the rows of those projects, and of no other, outside `kept_metric_minutes(now)`, those among `rows` too.
///   All of it or nothing. Reports of the same projects at the same moment, in whatever order each names them, never
///   stop each other (`specs/tla/MinuteReports.tla`): an old row that one is forgetting already is left to it.
/// - `record` does the same for one project.
/// - `read` returns the project's rows from minute `since` on (`since` included), of one revision or of all,
///   ordered by minute, then revision, then server.
/// - `read_projects` returns the rows of each of `projects` from minute `since` on, with the project each is of,
///   ordered by project, then as `read` orders them: what the autoscaler reads of a team at once (decision 0093).
pub trait MetricStore: Send + Sync {
    fn record_projects(
        &self,
        rows: Vec<(ProjectId, MetricRow)>,
        now: Timestamp,
    ) -> impl Future<Output = Result<(), MetricStoreError>> + Send;

    fn record(
        &self,
        project: &ProjectId,
        rows: Vec<MetricRow>,
        now: Timestamp,
    ) -> impl Future<Output = Result<(), MetricStoreError>> + Send {
        self.record_projects(rows.into_iter().map(|row| (project.clone(), row)).collect(), now)
    }

    fn read(
        &self,
        project: &ProjectId,
        revision: Option<&str>,
        since: u64,
    ) -> impl Future<Output = Result<Vec<MetricRow>, MetricStoreError>> + Send;

    fn read_projects(
        &self,
        projects: &[ProjectId],
        since: u64,
    ) -> impl Future<Output = Result<Vec<(ProjectId, MetricRow)>, MetricStoreError>> + Send;
}
