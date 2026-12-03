//! Where the control plane keeps background jobs (decision 0057, `specs/tla/BackgroundJobs.tla`): queued by apps
//! and people, handed to the agent of production's server once due, and settled by its reports.

use std::future::Future;

use weft_domain::{BackgroundJob, BackgroundJobId, Outcome, ProjectId, ServerId, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BackgroundJobError {
    #[error("background jobs are unavailable: {0}")]
    Unavailable(String),
    #[error("this project has {0} jobs waiting already: let some finish before queuing more")]
    Full(u64),
    #[error("no background job {0}")]
    Unknown(BackgroundJobId),
    #[error("this server's delivery of the job is not the one it holds: its report changes nothing")]
    NotHeld,
}

/// Every project's background jobs, however many control planes share them.
///
/// - `enqueue` adds the job unless its project already has `most` waiting or being delivered, in one step, so
///   two enqueues at once never take a project past `most`.
/// - `claim` first lapses every delivery of `projects` whose lease has run out (`Delivery::lapse`), then hands
///   `server` up to `most` of their due jobs, earliest due first, each to one server: of two claims at once, a
///   job goes to one of them (`Delivery::claim`).
/// - `report` applies `server`'s report of `attempt` (`Delivery::report`) as one compare-and-set; one for a
///   delivery the job no longer holds is `NotHeld` and changes nothing.
/// - `next_due` is the earliest time one of `projects`' jobs comes due or one of its deliveries lapses.
/// - `list` is a project's newest `most` jobs, newest first.
/// - `prune` drops the done and dead jobs kept past `Delivery::kept_until`, and says how many.
pub trait BackgroundJobStore: Send + Sync {
    fn enqueue(
        &self,
        job: BackgroundJob,
        most: u64,
    ) -> impl Future<Output = Result<BackgroundJob, BackgroundJobError>> + Send;

    fn claim(
        &self,
        projects: &[ProjectId],
        server: &ServerId,
        now: Timestamp,
        most: usize,
    ) -> impl Future<Output = Result<Vec<BackgroundJob>, BackgroundJobError>> + Send;

    fn report(
        &self,
        job: &BackgroundJobId,
        server: &ServerId,
        attempt: u32,
        outcome: Outcome,
        now: Timestamp,
    ) -> impl Future<Output = Result<BackgroundJob, BackgroundJobError>> + Send;

    fn next_due(
        &self,
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<Option<Timestamp>, BackgroundJobError>> + Send;

    fn list(
        &self,
        project: &ProjectId,
        most: usize,
    ) -> impl Future<Output = Result<Vec<BackgroundJob>, BackgroundJobError>> + Send;

    fn prune(&self, now: Timestamp) -> impl Future<Output = Result<u64, BackgroundJobError>> + Send;
}
