//! A job's end the control plane has not answered for: out of reach as the job ended, or failing at it. The report is
//! kept and sent again with every turn, before anything more is claimed, for as long as it takes, and what follows a
//! report is done once it is taken; everything else a turn does goes on meanwhile, and so do the agent's other loops.
//! An answer that refuses it ends it: the control plane has ended the job, or handed it on.
//!
//! An agent that stops lets go of it. Nothing of it is kept for the next one, since the control plane does not wait for
//! a server that may be gone: a job it never heard the end of runs out of its lease, and one whose end it has in its
//! queue alone is carried on from there (decision 0040).

use std::sync::PoisonError;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use weft_contracts::{ApiError, AssignedJob, ErrorCode, Work};

use crate::archive::Made;
use crate::build_cache::ProjectCache;
use crate::claimed::{renewed_every, said, span};
use crate::{Agent, Done, client, moves, work};

/// A job done here, and what its report says and is followed by.
pub(crate) struct Owed {
    job: AssignedJob,
    outcome: Result<(), String>,
    ending: client::Ending,
    built: Made,
    /// Built here, not taken from the team's bucket nor skipped.
    fresh: bool,
    cache: Option<ProjectCache>,
    /// When its lease was last renewed, or its work was done.
    renewed: Instant,
}

impl Owed {
    pub(crate) fn new(job: &AssignedJob, outcome: Result<(), String>, worked: work::Worked) -> Self {
        let fresh = outcome.is_ok() && worked.fresh && worked.skipped.is_none();
        let ending = client::Ending {
            warnings: worked.warnings,
            commit: worked.built.commit.clone(),
            commit_message: worked.built.note.as_ref().map(|note| note.message().to_owned()),
            skipped: worked.skipped,
            running: worked.running.filter(|_| outcome.is_ok()),
            exit_code: worked.exit_code,
        };
        let (job, built, cache) = (job.clone(), worked.built, worked.cache);
        Self { job, outcome, ending, built, fresh, cache, renewed: Instant::now() }
    }
}

impl Agent {
    /// Reports `owed` and does what follows from it, or keeps it for the next turn when it got no answer.
    pub(crate) fn tell(&self, mut owed: Owed) -> Result<Done, ApiError> {
        let reached =
            self.asked_routes().map(|table| moves::reports(&table, &*self.apps)).unwrap_or_default();
        // As a claim would, for a server that makes none: it is heard from, and its moves go on. And the lease its
        // report is taken by is kept.
        let calls_in = !reached.is_empty() || owed.renewed.elapsed() >= renewed_every(&owed.job);
        if calls_in {
            owed.renewed = Instant::now();
        }
        // A renewal refused says nothing here: the report may just have been taken, and its own answer says.
        let answer = self.beside(&owed.job, &AtomicBool::new(true), || {
            if calls_in {
                let _ = self.client.renew(&owed.job.id, reached);
            }
            self.client.report(&owed.job.id, &owed.outcome, owed.ending.clone())
        });
        let reported = match answer {
            Ok(()) => true,
            Err(refused) if refused.code == ErrorCode::Conflict => false,
            Err(refused) if matches!(refused.code, ErrorCode::NotFound | ErrorCode::InvalidInput) => {
                return Err(refused);
            }
            Err(error) => {
                let why = format!("the report of {} is sent again: {}", owed.job.id, error.message);
                *self.owed.lock().unwrap_or_else(PoisonError::into_inner) = Some(owed);
                return Err(ApiError::new(error.code, why));
            }
        };
        let Owed { job, outcome, built, fresh, cache, .. } = owed;
        let done = said(Done { job: job.id.clone(), outcome, reported });
        self.unbuilt.ended(&job, &done.outcome, self.apps.now());
        if reported {
            // A build made here is kept in the team's bucket, once it is live, for any server that lacks it; a
            // prebuild was kept there before it was reported (decision 0094).
            if fresh && !matches!(job.work, Work::Build { ahead: true, .. }) {
                self.keep(&job, built);
            }
            // A ready build may have gone live: tell the router now rather than on the next turn, and
            // stop what it replaced.
            self.sync()?;
            // What it keeps for the next build, packed now: the next build waits for that, not the upload.
            if let (Work::Build { revision, .. }, Some(cache)) = (&job.work, cache.filter(|_| fresh)) {
                self.send_cache(&cache, revision, &job.id);
            }
        }
        Ok(done)
    }

    /// Sends again the report that got no answer, if there is one.
    pub(crate) fn tell_again(&self) -> Result<Option<Done>, ApiError> {
        let owed = self.owed.lock().unwrap_or_else(PoisonError::into_inner).take();
        let Some(owed) = owed else { return Ok(None) };
        let span = span(&owed.job);
        let _in = span.enter();
        self.tell(owed).map(Some)
    }

    /// Whether a build made here waits for its report to be answered with no table routing it yet: its app is up, and
    /// is left as it is until then (`Apps::building`).
    pub(crate) fn owes_what_no_table_routes(&self) -> bool {
        let owed = self.owed.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(Work::Build { project, revision, .. }) = owed.as_ref().map(|owed| &owed.job.work) else {
            return false;
        };
        let table = self.last_routes().unwrap_or_default();
        !table.every_route().any(|route| &route.project == project && &route.revision == revision)
    }

    /// Lets go of a report that got no answer as the agent stops, and says so.
    pub(crate) fn leave_owed(&self) {
        if let Some(owed) = self.owed.lock().unwrap_or_else(PoisonError::into_inner).take() {
            tracing::warn!(
                id = %owed.job.id,
                "a job ended with its report not answered: the control plane ends it by itself"
            );
        }
    }
}

#[cfg(test)]
#[path = "owed_tests.rs"]
mod tests;
