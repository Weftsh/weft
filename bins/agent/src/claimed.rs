//! A job the control plane handed this server (decision 0172): done and reported inside a span of its own, from its
//! claim to its report, so what the agent says of it names it, on the thread that does it and on the one that keeps
//! its lease, and the job's end is said once, in its span. A job may take as long as a build may, and no claim is made
//! meanwhile, so another thread keeps the routing table: who was removed, what was rolled back and what a firewall now
//! refuses reach the router within seconds all the same (decisions 0019 and 0043).

use std::sync::PoisonError;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use weft_contracts::{ApiError, AssignedJob, ErrorCode, Work};

use crate::owed::Owed;
use crate::sending::Report;
use crate::{Agent, Done, Turn, moves, work};

/// How often the routing table is read while no claim is held (`table`): while a job runs, or as often as the agent
/// polls where that is sooner, but never without a pause.
pub(crate) const FOLLOWED_EVERY: Duration = Duration::from_secs(2);
const FOLLOWED_AT_MOST_EVERY: Duration = Duration::from_millis(100);

/// Sets its flag as it goes, so a job that panics ends the threads beside it too: a scope waits for its threads, and
/// the agent would keep the job's lease for good.
struct Finishes<'a>(&'a AtomicBool);

impl Drop for Finishes<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// When the routing table is first read beside what is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FirstRead {
    AtOnce,
    /// After as long as between any two.
    Later,
}

impl Agent {
    /// Does `job` and reports it, in its span, and says how it ended.
    pub(crate) fn do_claimed(&self, job: &AssignedJob) -> Result<Turn, ApiError> {
        let span = span(job);
        let _in = span.enter();
        tracing::info!(lease_seconds = job.lease_seconds, "taken");
        self.work_and_report(job).map(Turn::Worked)
    }

    fn work_and_report(&self, job: &AssignedJob) -> Result<Done, ApiError> {
        let _working = self.working.lock().unwrap_or_else(PoisonError::into_inner);
        self.table.job_begins();
        if let Work::Build { project, revision, .. } = &job.work {
            // The rest of a build that was deleted goes before anything of it is made again.
            let _nothing_deleted = self.deletion_turn();
            self.apps.building(weft_contracts::Upstreams::key(project, revision));
        }
        let lost = AtomicBool::new(false);
        let mut worked = work::Worked::default();
        let outcome = self.beside(job, &lost, || self.work(job, &mut worked));
        // The rest of the build's log goes before its outcome, so a failed build has all of its output in place.
        self.ship_logs();
        if lost.load(Ordering::SeqCst) {
            return Ok(said(Done { job: job.id.clone(), outcome, reported: false }));
        }
        self.tell(Owed::new(job, outcome, worked))
    }

    /// `doing`, with the job's lease renewed and the routing table read beside it, each on a thread of its own, until
    /// it is done. `lost` is set once the lease is not this server's any more, which is said unless it was set before.
    ///
    /// The table is read at once, and `doing` is not over before it was: the claim that gave the job said nothing of
    /// the table, and the one before may have ended without a read (`HeldClaim.tla`, `Work`).
    pub(crate) fn beside<T>(&self, job: &AssignedJob, lost: &AtomicBool, doing: impl FnOnce() -> T) -> T {
        self.beside_from(FirstRead::AtOnce, job, lost, doing)
    }

    /// `beside`, for the report of a job that was done, whose table is read right after it.
    pub(crate) fn beside_a_report<T>(&self, job: &AssignedJob, doing: impl FnOnce() -> T) -> T {
        self.beside_from(FirstRead::Later, job, &AtomicBool::new(true), doing)
    }

    fn beside_from<T>(
        &self,
        first: FirstRead,
        job: &AssignedJob,
        lost: &AtomicBool,
        doing: impl FnOnce() -> T,
    ) -> T {
        let span = tracing::Span::current();
        let finished = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let finishes = Finishes(&finished);
            let renewing = scope.spawn(|| {
                let _in = span.enter();
                self.keep_renewing(job, &finished, lost);
            });
            let following = scope.spawn(|| {
                let _in = span.enter();
                self.follow_routes(first, job, &finished);
            });
            let done = doing();
            drop(finishes);
            // Woken, so that what is done waits for neither's next look.
            renewing.thread().unpark();
            following.thread().unpark();
            done
        })
    }

    /// Renews the lease every third of its length until the work is done. A Conflict marks the lease lost so
    /// the outcome is not reported, but renewing continues: each call still heartbeats the server before the
    /// control plane refuses, so a doomed long build cannot look offline while it finishes.
    fn keep_renewing(&self, job: &AssignedJob, finished: &AtomicBool, lost: &AtomicBool) {
        until(finished, renewed_every(job), || {
            // A failed call is tried again next tick; only an explicit "not yours" marks the lease lost.
            if let Err(error) = self.client.renew(&job.id, Vec::new())
                && error.code == ErrorCode::Conflict
                && !lost.swap(true, Ordering::SeqCst)
            {
                tracing::warn!(
                    "the lease was lost: the control plane no longer holds the job for this server"
                );
            }
        });
    }

    /// Reads the routing table for the router every few seconds until the work is done, and says how far this server
    /// has got with each move the table shows it: the router holds a leaving app's visitors until then. What the apps
    /// are doing goes on being said too, and with it what is served until the work is done; beside this thread (`sending`),
    /// which the work and its report wait for as they end.
    fn follow_routes(&self, first: FirstRead, job: &AssignedJob, finished: &AtomicBool) {
        let mut failing = false;
        let mut follow = || {
            let followed = self.refresh_routes(true).and_then(|table| {
                self.sending.ask(Report::States);
                let reached = moves::reports(&table, &*self.apps);
                if reached.is_empty() { Ok(()) } else { self.client.renew(&job.id, reached) }
            });
            // Said once until it works again. A lease that was lost is the other thread's to say.
            let failed = followed.err().filter(|error| error.code != ErrorCode::Conflict);
            if let Some(error) = &failed
                && !failing
            {
                tracing::warn!(error = %error.message, "the routing table was not read while a job runs, trying again");
            }
            failing = failed.is_some();
        };
        if first == FirstRead::AtOnce {
            follow();
        }
        until(finished, self.config.poll.clamp(FOLLOWED_AT_MOST_EVERY, FOLLOWED_EVERY), follow);
    }
}

/// How often the lease of `job` is renewed: every third of its length.
pub(crate) fn renewed_every(job: &AssignedJob) -> Duration {
    Duration::from_millis(job.lease_seconds.saturating_mul(1000) / 3).max(Duration::from_millis(100))
}

/// `work` each time `every` has passed, until `finished` is set, which is looked at more often.
fn until(finished: &AtomicBool, every: Duration, mut work: impl FnMut()) {
    let tick = Duration::from_millis(50).min(every);
    let mut worked = Instant::now();
    while !finished.load(Ordering::SeqCst) {
        std::thread::park_timeout(tick);
        if worked.elapsed() >= every && !finished.load(Ordering::SeqCst) {
            work();
            worked = Instant::now();
        }
    }
}

/// `job{id kind project revision}`, where `kind` is what the control plane's span calls it too.
pub(crate) fn span(job: &AssignedJob) -> tracing::Span {
    let unsaid = String::new();
    let (kind, project, revision) = match &job.work {
        Work::Build { again: true, project, revision, .. } => ("rebuild", project, revision),
        Work::Build { ahead: true, project, revision, .. } => ("prebuild", project, revision),
        Work::Build { project, revision, .. } => ("build", project, revision),
        Work::Run { project, revision, .. } => ("run", project, revision),
        Work::Unknown => ("unknown", &unsaid, &unsaid),
    };
    tracing::info_span!("job", id = %job.id, kind, project = %project, revision = %revision)
}

/// Says how `done` ended, in the job's span, and hands it back.
pub(crate) fn said(done: Done) -> Done {
    let unreported = if done.reported { "" } else { " (not reported: the lease was lost)" };
    match &done.outcome {
        Ok(()) => tracing::info!("succeeded{unreported}"),
        Err(reason) => tracing::warn!(%reason, "failed{unreported}"),
    }
    done
}

#[cfg(test)]
#[path = "claimed_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "beside_a_job_tests.rs"]
pub(crate) mod beside_a_job;
