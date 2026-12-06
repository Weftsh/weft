//! Where the control plane keeps what each app did by the minute (decision 0054): one row per deployment,
//! server and minute, as its agent last sent it, for a day.

use std::future::Future;

use weft_domain::{MinuteTotals, ProjectId};

/// A minute in milliseconds.
pub const MINUTE_MS: u64 = 60_000;

/// How many minutes before a project's newest are kept: a day.
pub const KEPT_METRIC_MINUTES: u64 = 24 * 60;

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
/// - `record` keeps each row, in place of any kept for the same revision, server and minute (an agent sends the
///   minute in progress again as it grows), then forgets the project's rows from more than
///   `KEPT_METRIC_MINUTES` before the newest minute it keeps.
/// - `read` returns the project's rows from minute `since` on (`since` included), of one revision or of all,
///   ordered by minute, then revision, then server.
/// - `read_projects` returns the rows of each of `projects` from minute `since` on, with the project each is of,
///   ordered by project, then as `read` orders them: what the autoscaler reads of a team at once (decision 0093).
pub trait MetricStore: Send + Sync {
    fn record(
        &self,
        project: &ProjectId,
        rows: Vec<MetricRow>,
    ) -> impl Future<Output = Result<(), MetricStoreError>> + Send;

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
