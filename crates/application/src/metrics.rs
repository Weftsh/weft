//! What each app did by the minute (decision 0054): the minutes agents send, kept by project, and read back by
//! `weft metrics` and the MCP tool, each minute summed across a project's deployments and servers.

use std::collections::BTreeMap;

use weft_domain::{MinuteTotals, ProjectId, RevisionId, Timestamp};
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

/// The ports the metric use cases need.
#[derive(Debug)]
pub struct Metrics<'a, S> {
    pub store: &'a S,
}

impl<S: MetricStore> Metrics<'_, S> {
    /// Keeps what an agent sent, each row put at the start of its minute, and says how many: a row from more than a day
    /// ago, or from a server whose clock is ahead, is not kept (`kept_metric_minutes`).
    pub async fn record(
        &self,
        project: &ProjectId,
        rows: Vec<MetricRow>,
        now: Timestamp,
    ) -> Result<usize, MetricsError> {
        if rows.len() > MAX_ROWS_PER_BATCH {
            return Err(MetricsError::TooMany);
        }
        let window = kept_metric_minutes(now);
        let rows: Vec<MetricRow> = rows
            .into_iter()
            .map(|row| MetricRow { minute: row.minute - row.minute % MINUTE_MS, ..row })
            .filter(|row| window.contains(&row.minute))
            .collect();
        let kept = rows.len();
        self.store.record(project, rows, now).await?;
        Ok(kept)
    }

    /// The project's last `minutes` minutes (`DEFAULT_MINUTES` unless said, at most a day) up to and including
    /// the one `now` is in, of one deployment or all, each summed across deployments and servers, oldest first.
    /// A minute nothing was sent for is left out.
    pub async fn read(
        &self,
        project: &ProjectId,
        revision: Option<&RevisionId>,
        minutes: Option<u64>,
        now: Timestamp,
    ) -> Result<Vec<Minute>, MetricsError> {
        let minutes = minutes.unwrap_or(DEFAULT_MINUTES).clamp(1, KEPT_METRIC_MINUTES);
        let current = now.as_millis() - now.as_millis() % MINUTE_MS;
        let since = current.saturating_sub((minutes - 1) * MINUTE_MS);
        let mut rows = self.store.read(project, revision.map(RevisionId::as_str), since).await?;
        // One dated ahead, which an older release kept, goes as the project's next minute comes: until then it is no
        // minute anyone asked for.
        let window = kept_metric_minutes(now);
        rows.retain(|row| window.contains(&row.minute));
        Ok(by_minute(rows))
    }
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
