//! Where the control plane keeps the activity log: what the platform did on its own, and why.

use std::collections::BTreeSet;
use std::future::Future;

use weft_domain::{Activity, TeamId};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ActivityStoreError {
    #[error("the activity log is unavailable: {0}")]
    Unavailable(String),
}

/// The activity log, one per team (decision 0041), newest first.
///
/// - `record` adds an entry to its team's log; entries are never changed or removed.
/// - `recent` returns a team's newest `limit` entries, newest first (entries recorded at the same time, in the
///   reverse of the order they were recorded); `recent_by` the same of one author's (`by`) alone. Another
///   team's entries are never among them.
/// - `recent_done_and_not` returns the newest `limit` of what was done and the newest `limit` of what was not (a dry
///   run, a request refused), together newest first: however many of one there are, the other's are among them.
/// - `recent_by_of` gives what `recent_by` answers for each of many teams, by team, and newest first within each: the
///   newest `limit` of each, however many another has. A team named twice is read once, and no other team's are given.
pub trait ActivityStore: Send + Sync {
    fn record(&self, entry: Activity) -> impl Future<Output = Result<(), ActivityStoreError>> + Send;

    fn recent(
        &self,
        team: &TeamId,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<Activity>, ActivityStoreError>> + Send;

    fn recent_done_and_not(
        &self,
        team: &TeamId,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<Activity>, ActivityStoreError>> + Send;

    fn recent_by(
        &self,
        team: &TeamId,
        by: &str,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<Activity>, ActivityStoreError>> + Send;

    /// This reads each team's `recent_by`; a store that can answer in one read does so instead.
    fn recent_by_of(
        &self,
        teams: &[TeamId],
        by: &str,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<Activity>, ActivityStoreError>> + Send {
        async move {
            let mut all = Vec::new();
            for team in teams.iter().collect::<BTreeSet<_>>() {
                all.extend(self.recent_by(team, by, limit).await?);
            }
            Ok(all)
        }
    }
}
