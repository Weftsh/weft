//! A job the control plane handed this server (decision 0172): done and reported inside a span of its own, from its
//! claim to its report, so what the agent says of it names it, on the thread that does it and on the one that keeps
//! its lease, and the job's end is said once, in its span. A job may take as long as a build may, and no claim is made
//! meanwhile, so another thread keeps the routing table: who was removed, what was rolled back and what a firewall now
//! refuses reach the router within seconds all the same (decisions 0019 and 0043).

use std::sync::PoisonError;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use weft_contracts::{ApiError, AssignedJob, ErrorCode, Work};

use crate::{Agent, Done, Turn, client, work};

/// How often the routing table is read while a job runs, or as often as the agent polls where that is sooner, but
/// never without a pause.
const FOLLOWED_EVERY: Duration = Duration::from_secs(2);
const FOLLOWED_AT_MOST_EVERY: Duration = Duration::from_millis(100);

/// Sets its flag as it goes, so a job that panics ends the threads beside it too: a scope waits for its threads, and
/// the agent would keep the job's lease for good.
struct Finishes<'a>(&'a AtomicBool);

impl Drop for Finishes<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl Agent {
    /// Does `job` and reports it, in its span, and says how it ended.
    pub(crate) fn do_claimed(&self, job: &AssignedJob) -> Result<Turn, ApiError> {
        let span = span(job);
        let _in = span.enter();
        tracing::info!(lease_seconds = job.lease_seconds, "taken");
        self.work_and_report(job, &span)
    }

    fn work_and_report(&self, job: &AssignedJob, span: &tracing::Span) -> Result<Turn, ApiError> {
        let _working = self.working.lock().unwrap_or_else(PoisonError::into_inner);
        if let Work::Build { project, revision, .. } = &job.work {
            self.apps.building(weft_contracts::Upstreams::key(project, revision));
        }
        let lost = AtomicBool::new(false);
        let finished = AtomicBool::new(false);
        let (outcome, worked) = std::thread::scope(|scope| {
            let _finishes = Finishes(&finished);
            scope.spawn(|| {
                let _in = span.enter();
                self.keep_renewing(job, &finished, &lost);
            });
            scope.spawn(|| {
                let _in = span.enter();
                self.follow_routes(job, &finished);
            });
            let mut worked = work::Worked::default();
            let outcome = self.work(job, &mut worked);
            (outcome, worked)
        });
        // The rest of the build's log goes before its outcome, so a failed build has all of its output in place.
        self.ship_logs();
        if lost.load(Ordering::SeqCst) {
            return Ok(Turn::Worked(said(Done { job: job.id.clone(), outcome, reported: false })));
        }
        let fresh = outcome.is_ok() && worked.fresh && worked.skipped.is_none();
        let running = worked.running.filter(|_| outcome.is_ok());
        let ending = client::Ending {
            warnings: worked.warnings,
            commit: worked.built.commit.clone(),
            commit_message: worked.built.note.as_ref().map(|note| note.message().to_owned()),
            skipped: worked.skipped,
            running,
            exit_code: worked.exit_code,
        };
        let reported = match self.client.report(&job.id, &outcome, ending) {
            Ok(()) => true,
            Err(error) if error.code == ErrorCode::Conflict => false,
            Err(error) => return Err(error),
        };
        let done = said(Done { job: job.id.clone(), outcome, reported });
        if reported {
            self.standing_in.told();
            // A build made here is kept in the team's bucket, once it is live, for any server that lacks it; a
            // prebuild was kept there before it was reported (decision 0094).
            if fresh && !matches!(job.work, Work::Build { ahead: true, .. }) {
                self.keep(job, worked.built);
            }
            // A ready build may have gone live: tell the router now rather than on the next turn, and
            // stop what it replaced.
            self.sync()?;
            // What it keeps for the next build, packed now: the next build waits for that, not the upload.
            if let (Work::Build { revision, .. }, Some(cache)) =
                (&job.work, worked.cache.as_ref().filter(|_| fresh))
            {
                self.send_cache(cache, revision, &job.id);
            }
        }
        Ok(Turn::Worked(done))
    }

    /// Renews the lease every third of its length until the work is done. A Conflict marks the lease lost so
    /// the outcome is not reported, but renewing continues: each call still heartbeats the server before the
    /// control plane refuses, so a doomed long build cannot look offline while it finishes.
    fn keep_renewing(&self, job: &AssignedJob, finished: &AtomicBool, lost: &AtomicBool) {
        let every =
            Duration::from_millis(job.lease_seconds.saturating_mul(1000) / 3).max(Duration::from_millis(100));
        until(finished, every, || {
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
    /// has got with each move the table shows it: the router holds a leaving app's visitors until then. What it serves
    /// is said too, once it changed: production may wait for the very build the job makes (`standing_in`).
    fn follow_routes(&self, job: &AssignedJob, finished: &AtomicBool) {
        let mut failing = false;
        until(finished, self.config.poll.clamp(FOLLOWED_AT_MOST_EVERY, FOLLOWED_EVERY), || {
            let followed = self.refresh_routes(true).and_then(|table| {
                self.ship_states();
                let reached = self.moved(&table);
                if reached.is_empty() { Ok(()) } else { self.client.renew(&job.id, reached) }
            });
            // Said once until it works again. A lease that was lost is the other thread's to say.
            let failed = followed.err().filter(|error| error.code != ErrorCode::Conflict);
            if let Some(error) = &failed
                && !failing
            {
                eprintln!("the routing table was not read while a job runs, trying again: {}", error.message);
            }
            failing = failed.is_some();
        });
    }
}

/// `work` each time `every` has passed, until `finished` is set, which is looked at more often.
fn until(finished: &AtomicBool, every: Duration, mut work: impl FnMut()) {
    let tick = Duration::from_millis(50).min(every);
    let mut waited = Duration::ZERO;
    while !finished.load(Ordering::SeqCst) {
        std::thread::sleep(tick);
        waited += tick;
        if waited >= every {
            waited = Duration::ZERO;
            work();
        }
    }
}

/// `job{id kind project revision}`, where `kind` is what the control plane's span calls it too.
fn span(job: &AssignedJob) -> tracing::Span {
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
fn said(done: Done) -> Done {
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
mod beside_a_job;
