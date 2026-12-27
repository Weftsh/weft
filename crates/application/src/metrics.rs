//! What each app did by the minute (decision 0054): the minutes agents send, kept by project, and read back by
//! `weft metrics` and the MCP tool, each minute summed across a project's deployments and servers.

use std::collections::BTreeMap;

use weft_domain::{Fullness, MinuteTotals, ProjectId, Timestamp};
use weft_ports::{
    KEPT_METRIC_MINUTES, MINUTE_MS, MetricRow, MetricStore, MetricStoreError, kept_metric_minutes,
};

/// The most rows one agent call may send: a minute of a busy server's apps.
pub const MAX_ROWS_PER_BATCH: usize = 1_000;
/// The minutes read unless asked for more: the last hour.
pub const DEFAULT_MINUTES: u64 = 60;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MetricsError {
    #[error("at most {MAX_ROWS_PER_BATCH} minutes at a time")]
    TooMany,
    #[error("{0}")]
    Store(#[from] MetricStoreError),
}

/// One minute of a project, summed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Minute {
    /// When it began, in milliseconds since the Unix epoch.
    pub at: u64,
    pub totals: MinuteTotals,
}

/// The instance nearest its own memory limit in some minutes, and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fullest {
    /// When the minute it was read in began, in milliseconds since the Unix epoch: the newest of those as full.
    pub at: u64,
    pub held: Fullness,
}

/// What was read of a project's minutes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Read {
    /// Each minute summed across deployments and servers, oldest first.
    pub minutes: Vec<Minute>,
    /// The fullest instance of each deployment that had one measured.
    fullest: BTreeMap<String, Fullest>,
}

impl Read {
    /// `rows` as they are shown at `now`: each minute summed across deployments and servers, oldest first, with each
    /// deployment's fullest instance. A minute nothing was sent for is left out.
    #[must_use]
    pub fn of(mut rows: Vec<MetricRow>, now: Timestamp) -> Self {
        // One dated ahead, which an older release kept, goes as the project's next minute comes: until then it is no
        // minute anyone asked for.
        let window = kept_metric_minutes(now);
        rows.retain(|row| window.contains(&row.minute));
        Self { fullest: by_deployment(&rows), minutes: by_minute(rows) }
    }

    /// Whether any deployment's fullest instance was measured.
    #[must_use]
    pub fn measured(&self) -> bool {
        !self.fullest.is_empty()
    }

    /// The fullest instance of the deployments `among` says yes to.
    #[must_use]
    pub fn fullest(&self, among: impl Fn(&str) -> bool) -> Option<Fullest> {
        let theirs = self.fullest.iter().filter(|(revision, _)| among(revision)).map(|(_, fullest)| *fullest);
        theirs.max_by(|a, b| a.held.by_share(&b.held).then(a.at.cmp(&b.at)))
    }
}

/// When the first of the last `minutes` minutes (`DEFAULT_MINUTES` unless said, at most a day) up to and including the one
/// `now` is in began.
#[must_use]
pub fn since(minutes: Option<u64>, now: Timestamp) -> u64 {
    let minutes = minutes.unwrap_or(DEFAULT_MINUTES).clamp(1, KEPT_METRIC_MINUTES);
    let current = now.as_millis() - now.as_millis() % MINUTE_MS;
    current.saturating_sub((minutes - 1) * MINUTE_MS)
}

/// The ports the metric use cases need.
#[derive(Debug)]
pub struct Metrics<'a, S> {
    pub store: &'a S,
}

impl<S: MetricStore> Metrics<'_, S> {
    /// Keeps what an agent sent of its apps, each row put at the start of its minute, and says how many: a row from more
    /// than a day ago, or from a server whose clock is ahead, is not kept (`kept_metric_minutes`), nor has it any of its
    /// project's forgotten.
    pub async fn record_projects(
        &self,
        rows: Vec<(ProjectId, MetricRow)>,
        now: Timestamp,
    ) -> Result<usize, MetricsError> {
        if rows.len() > MAX_ROWS_PER_BATCH {
            return Err(MetricsError::TooMany);
        }
        let window = kept_metric_minutes(now);
        let rows: Vec<_> = rows
            .into_iter()
            .map(|(project, row)| (project, MetricRow { minute: row.minute - row.minute % MINUTE_MS, ..row }))
            .filter(|(_, row)| window.contains(&row.minute))
            .collect();
        let kept = rows.len();
        if kept > 0 {
            self.store.record_projects(rows, now).await?;
        }
        Ok(kept)
    }

    /// As `record_projects`, of one project.
    pub async fn record(
        &self,
        project: &ProjectId,
        rows: Vec<MetricRow>,
        now: Timestamp,
    ) -> Result<usize, MetricsError> {
        self.record_projects(rows.into_iter().map(|row| (project.clone(), row)).collect(), now).await
    }
}

/// The fullest instance of each deployment `rows` measured one of; of two as full, the newer.
fn by_deployment(rows: &[MetricRow]) -> BTreeMap<String, Fullest> {
    let mut fullest: BTreeMap<String, Fullest> = BTreeMap::new();
    for row in rows {
        let Some(held) = row.totals.fullest else { continue };
        let kept = fullest.entry(row.revision.clone()).or_insert(Fullest { at: row.minute, held });
        if held.by_share(&kept.held).then(row.minute.cmp(&kept.at)).is_gt() {
            *kept = Fullest { at: row.minute, held };
        }
    }
    fullest
}

/// Rows summed by minute, oldest first.
fn by_minute(rows: Vec<MetricRow>) -> Vec<Minute> {
    let mut summed: BTreeMap<u64, MinuteTotals> = BTreeMap::new();
    for row in rows {
        let minute = summed.entry(row.minute).or_default();
        *minute = minute.plus(row.totals);
    }
    summed.into_iter().map(|(at, totals)| Minute { at, totals }).collect()
}

#[cfg(test)]
#[path = "metrics_tests.rs"]
mod tests;
