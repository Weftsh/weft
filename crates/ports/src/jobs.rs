//! The queue of work for agents: Postgres in production (one transaction per call), memory in tests.

use std::future::Future;
use std::time::Duration;

use weft_domain::{Job, JobId, LeaseError, ServerId, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JobQueueError {
    #[error("no job {0}")]
    UnknownJob(JobId),
    #[error("{0}")]
    Lease(#[from] LeaseError),
    #[error("the job queue is unavailable: {0}")]
    Unavailable(String),
}

/// Jobs under leases (`weft_domain::Lease`), each call atomic.
///
/// - `enqueue` is idempotent: a job whose work (`JobKind::idempotency_key`) is already queued, running or
///   done is not added again, nor one whose `JobKind::pending_key` a queued or running job has; the
///   existing job is returned.
/// - `claim` leases to `server` the oldest claimable job that `eligible` accepts, or returns `None`.
/// - `waiting` lists the claimable jobs, oldest first, without claiming any.
/// - `renew` and `finish` succeed only for the server holding a live lease.
/// - `expire` fails the jobs whose last attempt ran out of lease, and returns them.
pub trait JobQueue: Send + Sync {
    fn enqueue(&self, job: Job) -> impl Future<Output = Result<Job, JobQueueError>> + Send;

    fn claim(
        &self,
        server: &ServerId,
        now: Timestamp,
        lease: Duration,
        eligible: &(dyn Fn(&Job) -> bool + Sync),
    ) -> impl Future<Output = Result<Option<Job>, JobQueueError>> + Send;

    fn waiting(&self, now: Timestamp) -> impl Future<Output = Result<Vec<Job>, JobQueueError>> + Send;

    fn renew(
        &self,
        job: &JobId,
        server: &ServerId,
        now: Timestamp,
        lease: Duration,
    ) -> impl Future<Output = Result<(), JobQueueError>> + Send;

    fn finish(
        &self,
        job: &JobId,
        server: &ServerId,
        now: Timestamp,
        outcome: Result<(), String>,
    ) -> impl Future<Output = Result<Job, JobQueueError>> + Send;

    fn expire(&self, now: Timestamp) -> impl Future<Output = Result<Vec<Job>, JobQueueError>> + Send;

    fn get(&self, job: &JobId) -> impl Future<Output = Result<Option<Job>, JobQueueError>> + Send;
}
