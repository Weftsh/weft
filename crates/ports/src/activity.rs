//! Where the control plane keeps the activity log: what the platform did on its own, and why.

use std::future::Future;

use weft_domain::Activity;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ActivityStoreError {
    #[error("the activity log is unavailable: {0}")]
    Unavailable(String),
}

/// The activity log, newest first.
///
/// - `record` adds an entry; entries are never changed or removed.
/// - `recent` returns the newest `limit` entries, newest first (entries recorded at the same time, in the
///   reverse of the order they were recorded); `recent_by` the same of one author's (`by`) alone.
pub trait ActivityStore: Send + Sync {
    fn record(&self, entry: Activity) -> impl Future<Output = Result<(), ActivityStoreError>> + Send;

    fn recent(&self, limit: usize) -> impl Future<Output = Result<Vec<Activity>, ActivityStoreError>> + Send;

    fn recent_by(
        &self,
        by: &str,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<Activity>, ActivityStoreError>> + Send;
}
