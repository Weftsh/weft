//! Weft's job queue, traced (decision 0172): each job is queued, handed out, ended and expired inside a span of its
//! own, `job{id kind key project revision}`, with a line for each, and its end is the telemetry event
//! `job.finished`, once. The use cases reach the queue only through `Traced`: the Rust rule pack's
//! `job-queue-untraced` refuses a write that goes around it.

use std::time::Duration;

use tracing::Span;
use weft_domain::analytics::telemetry;
use weft_domain::{Job, JobId, ProjectId, ServerId, Timestamp};
use weft_ports::{JobQueue, JobQueueError};

/// The queue `J`, every write to it traced.
pub(crate) struct Traced<'a, J: ?Sized>(pub(crate) &'a J);

/// The span a job's lines are in, wherever the control plane works on it.
pub(crate) fn span(job: &Job) -> Span {
    tracing::info_span!(
        "job",
        id = %job.id,
        kind = job.kind.name(),
        key = %job.kind.idempotency_key(),
        project = %job.kind.app().0,
        revision = %job.kind.revision(),
    )
}

impl<J: JobQueue + ?Sized> Traced<'_, J> {
    /// Queues `job`, or answers the job its work is already queued, running or done as.
    pub(crate) async fn enqueue(&self, job: Job) -> Result<Job, JobQueueError> {
        let asked = job.id.clone();
        let queued = self.0.enqueue(job).await?;
        span(&queued).in_scope(|| {
            if queued.id == asked {
                tracing::info!("queued");
            } else {
                tracing::info!("already queued");
            }
        });
        Ok(queued)
    }

    /// The next job of `projects` that `eligible` takes, handed to `server` under a lease.
    pub(crate) async fn claim(
        &self,
        server: &ServerId,
        projects: &[ProjectId],
        now: Timestamp,
        lease: Duration,
        eligible: &(dyn Fn(&Job) -> bool + Sync),
    ) -> Result<Option<Job>, JobQueueError> {
        let claimed = self.0.claim(server, projects, now, lease, eligible).await?;
        if let Some(job) = &claimed {
            span(job)
                .in_scope(|| tracing::info!(%server, attempt = job.lease.attempts, "handed to the server"));
        }
        Ok(claimed)
    }

    /// Ends the job `id` as its holder `server` says, and tells how it ended, once.
    pub(crate) async fn finish(
        &self,
        id: &JobId,
        server: &ServerId,
        now: Timestamp,
        outcome: Result<(), String>,
    ) -> Result<Job, JobQueueError> {
        let job = self.0.finish(id, server, now, outcome).await?;
        ended(&job, now);
        Ok(job)
    }

    /// Ends the job `id`, which waits, with nothing done for it, and tells how it ended, once; none if it waits no more.
    pub(crate) async fn close(
        &self,
        id: &JobId,
        server: &ServerId,
        now: Timestamp,
        outcome: Result<(), String>,
    ) -> Result<Option<Job>, JobQueueError> {
        let closed = self.0.close(id, server, now, outcome).await?;
        if let Some(job) = &closed {
            ended(job, now);
        }
        Ok(closed)
    }

    /// Fails each job whose last lease ran out, and tells how each ended, once.
    pub(crate) async fn expire(&self, now: Timestamp) -> Result<Vec<Job>, JobQueueError> {
        let expired = self.0.expire(now).await?;
        for job in &expired {
            ended(job, now);
        }
        Ok(expired)
    }

    /// The builds that ended a while ago with something that follows from it still to be done.
    pub(crate) async fn untold(&self, now: Timestamp) -> Result<Vec<Job>, JobQueueError> {
        let untold = self.0.untold(now).await?;
        for job in &untold {
            span(job).in_scope(|| tracing::warn!("ended, and nobody was told: carrying it on"));
        }
        Ok(untold)
    }

    /// Queues a build that succeeded again, what it built never having been told, or fails it once it may be tried no
    /// more.
    pub(crate) async fn build_again(&self, id: &JobId, now: Timestamp) -> Result<Job, JobQueueError> {
        let job = self.0.build_again(id, now).await?;
        span(&job).in_scope(|| tracing::warn!("its server's report was lost, so nobody knows what it built"));
        ended(&job, now);
        Ok(job)
    }

    /// The job's deployment has ended with it, and its team is told.
    pub(crate) async fn told(&self, id: &JobId) -> Result<(), JobQueueError> {
        self.0.told(id).await
    }
}

/// The line that says how `job` ended, and its telemetry event, in its span. Why a build failed is in the line, the
/// team's own log, and never in the event.
fn ended(job: &Job, now: Timestamp) {
    let Some(outcome) = job.lease.outcome() else { return };
    let _in = span(job).entered();
    match &job.lease.state {
        weft_domain::JobState::Failed { reason } => tracing::warn!(%reason, "{outcome}"),
        _ => tracing::info!("{outcome}"),
    }
    finished(job, outcome, now);
}

/// `job.finished`, once a job has ended: what product analytics may know of it (decision 0172).
fn finished(job: &Job, outcome: &str, now: Timestamp) {
    tracing::info!(
        target: telemetry::TARGET,
        event = telemetry::JOB_FINISHED,
        kind = job.kind.name(),
        outcome,
        attempts = job.lease.attempts,
        seconds = now.since(job.created_at).as_secs(),
        project = %job.kind.app().0,
    );
}

#[cfg(test)]
#[path = "traced_jobs_tests.rs"]
mod tests;
