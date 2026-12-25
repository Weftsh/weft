//! The queue of work for agents: Postgres in production (one transaction per call), memory in tests.

use std::collections::BTreeMap;
use std::future::Future;
use std::time::Duration;

use weft_domain::{Job, JobId, JobKind, LeaseError, Prebuild, ProjectId, RevisionId, ServerId, Timestamp};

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

/// How long the control plane that ended a build has to end its deployment before another may.
pub const UNTOLD_AFTER: Duration = Duration::from_secs(60);

/// Jobs under leases (`weft_domain::Lease`), each call atomic.
///
/// - `enqueue` is idempotent: a job whose work (`JobKind::idempotency_key`) is already queued, running or
///   done is not added again, nor one whose `JobKind::pending_key` a queued or running job has; the
///   existing job is returned. One someone asked for (`JobKind::is_asked_for`) is `Full` once its project has
///   `MOST_WAITING_JOBS` of them queued or running, in one step, so two at once never take a project past it.
/// - `there_already` says, in one read, which of `work` `enqueue` would not add, by its `JobKind::idempotency_key`, each with
///   the job `enqueue` would answer: the one with the same key in any state, or else the queued or running one with the
///   same `JobKind::pending_key`. It adds nothing and holds nothing: what is not in the answer is for `enqueue`, which
///   alone keeps the same work from being queued twice.
/// - `claim` leases to `server` the oldest claimable job of `projects` that `eligible` accepts, or returns `None`.
///   Of a deploy's own job and its prebuild it hands out one at a time (`Job::may_be_handed_out`), judged in the same
///   step as the claim: a prebuild only while the deploy's job waits, that job not while a server holds the prebuild's
///   lease. One it may not hand out is passed by for the next (`specs/tla/BuildServers.tla`).
/// - `close` ends a job that waits as `server` says, with nothing done for it and whatever stands beside it, or returns
///   `None` when it waits no longer: a prebuild nobody needs, a deploy that may not be built.
/// - `prebuilds` says what became of the prebuilds of those of `revisions` that are of `projects`, in one read. One that
///   is not in the answer has none.
/// - `waiting` lists the claimable jobs of `projects`, oldest first, without claiming any. Neither reads any other
///   project's, nor stops at a job it cannot read: one team's queue costs no other team's claims anything.
/// - `leased` lists the jobs of `projects` under a lease that lives at `now`, oldest first, each with the server that
///   holds it (`Lease::holder`): who is at work, whatever the job is.
/// - `unended` lists the deploys' own builds of `projects` that have not ended, or whose end is not told, in the order
///   they were queued: what may still end a deployment. A deployment whose build is not among them is ended by nothing.
/// - `open` counts what is asked for in `project` and queued or running: what `enqueue` holds to its most.
/// - `renew` and `finish` succeed only for the server holding a live lease.
/// - `expire` fails the jobs whose last attempt ran out of lease, and returns them.
///
/// A deploy's own build (`JobKind::is_deploy`) ends its deployment, which another store keeps: the control plane that
/// ended the job may stop, or fail, before it has ended the deployment too. So the queue holds such a job as untold
/// from the moment `finish` or `expire` ends it until `told` (`specs/tla/Deploys.tla`); any other job is told at once.
/// - `is_told` says whether a job ended and told; `told` marks it so, once its deployment has ended with it.
/// - `untold` hands out the builds that ended `UNTOLD_AFTER` ago or more and are not told, a hundred at most, each to
///   one caller in any `UNTOLD_AFTER`. Their server's report, sent until it is answered, may never come: it may be
///   gone.
/// - `build_again` queues a build that succeeded again, for a deployment that never heard what it built, or fails it
///   once it may be tried no more (`Lease::again`); it is held as untold only if it failed.
pub trait JobQueue: Send + Sync {
    fn enqueue(&self, job: Job) -> impl Future<Output = Result<Job, JobQueueError>> + Send;

    fn there_already(
        &self,
        work: &[&JobKind],
    ) -> impl Future<Output = Result<BTreeMap<String, Job>, JobQueueError>> + Send;

    fn claim(
        &self,
        server: &ServerId,
        projects: &[ProjectId],
        now: Timestamp,
        lease: Duration,
        eligible: &(dyn Fn(&Job) -> bool + Sync),
    ) -> impl Future<Output = Result<Option<Job>, JobQueueError>> + Send;

    fn close(
        &self,
        job: &JobId,
        server: &ServerId,
        now: Timestamp,
        outcome: Result<(), String>,
    ) -> impl Future<Output = Result<Option<Job>, JobQueueError>> + Send;

    fn prebuilds(
        &self,
        projects: &[ProjectId],
        revisions: &[RevisionId],
        now: Timestamp,
    ) -> impl Future<Output = Result<BTreeMap<RevisionId, Prebuild>, JobQueueError>> + Send;

    fn waiting(
        &self,
        projects: &[ProjectId],
        now: Timestamp,
    ) -> impl Future<Output = Result<Vec<Job>, JobQueueError>> + Send;

    fn leased(
        &self,
        projects: &[ProjectId],
        now: Timestamp,
    ) -> impl Future<Output = Result<Vec<Job>, JobQueueError>> + Send;

    fn unended(&self, projects: &[ProjectId])
    -> impl Future<Output = Result<Vec<Job>, JobQueueError>> + Send;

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

    fn untold(&self, now: Timestamp) -> impl Future<Output = Result<Vec<Job>, JobQueueError>> + Send;

    fn is_told(&self, job: &JobId) -> impl Future<Output = Result<bool, JobQueueError>> + Send;

    fn told(&self, job: &JobId) -> impl Future<Output = Result<(), JobQueueError>> + Send;

    fn build_again(
        &self,
        job: &JobId,
        now: Timestamp,
    ) -> impl Future<Output = Result<Job, JobQueueError>> + Send;

    fn get(&self, job: &JobId) -> impl Future<Output = Result<Option<Job>, JobQueueError>> + Send;
}
