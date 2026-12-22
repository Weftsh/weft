//! The queue of work for agents: Postgres in production (one transaction per call), memory in tests.

use std::future::Future;
use std::time::Duration;

use weft_domain::{Job, JobId, LeaseError, ProjectId, ServerId, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JobQueueError {
    #[error("no job {0}")]
    UnknownJob(JobId),
    #[error("{0}")]
    Lease(#[from] LeaseError),
    #[error(
        "this project has {0} deploys and commands waiting already: try again once one of them has ended"
    )]
    Full(usize),
    #[error("the job queue is unavailable: {0}")]
    Unavailable(String),
}

/// Jobs under leases (`weft_domain::Lease`), each call atomic.
///
/// - `enqueue` is idempotent: a job whose work (`JobKind::idempotency_key`) is already queued, running or
///   done is not added again, nor one whose `JobKind::pending_key` a queued or running job has; the
///   existing job is returned. One someone asked for (`JobKind::is_asked_for`) is `Full` once its project has
///   `MOST_WAITING_JOBS` of them queued or running, in one step, so two at once never take a project past it.
/// - `claim` leases to `server` the oldest claimable job of `projects` that `eligible` accepts, or returns `None`.
/// - `waiting` lists the claimable jobs of `projects`, oldest first, without claiming any. Neither reads any other
///   project's, nor stops at a job it cannot read: one team's queue costs no other team's claims anything.
/// - `open` counts what is asked for in `project` and queued or running: what `enqueue` holds to its most.
/// - `renew` and `finish` succeed only for the server holding a live lease.
/// - `expire` fails the jobs whose last attempt ran out of lease, and returns them.
pub trait JobQueue: Send + Sync {
    fn enqueue(&self, job: Job) -> impl Future<Output = Result<Job, JobQueueError>> + Send;

    fn claim(
        &self,
        server: &ServerId,
        projects: &[ProjectId],
        now: Timestamp,
        lease: Duration,
        eligible: &(dyn Fn(&Job) -> bool + Sync),
    ) -> impl Future<Output = Result<Option<Job>, JobQueueError>> + Send;

    fn waiting(
        &self,
        projects: &[ProjectId],
        now: Timestamp,
    ) -> impl Future<Output = Result<Vec<Job>, JobQueueError>> + Send;

    fn open(&self, project: &ProjectId) -> impl Future<Output = Result<usize, JobQueueError>> + Send;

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
