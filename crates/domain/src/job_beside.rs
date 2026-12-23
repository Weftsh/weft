//! A deploy's own job and its prebuild (decision 0094), side by side in the queue: which of the two may be handed out
//! while the other stands as it does (`specs/tla/BuildServers.tla`), and what became of a prebuild.

use crate::ids::{RevisionId, ServerId};
use crate::job::{Job, JobKind, JobState};
use crate::time::Timestamp;

/// What became of a deploy's prebuild. A deploy that has none has none of these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prebuild {
    /// It waits for a server: nobody took it yet, or the lease of the one that did ran out.
    Queued,
    /// This server holds its lease, and builds it.
    Held(ServerId),
    Done,
    /// It ended without a build, for this reason.
    Failed(String),
}

impl Prebuild {
    /// What became of `prebuild` at `now`.
    pub fn of(prebuild: &Job, now: Timestamp) -> Self {
        match &prebuild.lease.state {
            JobState::Leased { server, until } if now < *until => Self::Held(server.clone()),
            JobState::Queued | JobState::Leased { .. } => Self::Queued,
            JobState::Succeeded => Self::Done,
            JobState::Failed { reason } => Self::Failed(reason.clone()),
        }
    }
}

/// The key a deploy's own job is queued under (`JobKind::idempotency_key`).
pub fn deploy_key(revision: &RevisionId) -> String {
    format!("build:{revision}")
}

/// The key a deploy's prebuild is queued under.
pub fn prebuild_key(revision: &RevisionId) -> String {
    format!("prebuild:{revision}")
}

impl JobKind {
    /// The key of the job beside this one: a deploy's prebuild, or a prebuild's deploy. None for any other job.
    pub fn beside(&self) -> Option<String> {
        if self.is_deploy() {
            Some(prebuild_key(self.revision()))
        } else if self.is_ahead() {
            Some(deploy_key(self.revision()))
        } else {
            None
        }
    }
}

impl Job {
    /// Whether the job may be handed to a server at `now`, `beside` being the one queued beside it, if there is one: a
    /// prebuild only while its deploy's own job waits too, and a deploy's own job unless a server holds its prebuild.
    pub fn may_be_handed_out(&self, beside: Option<&Self>, now: Timestamp) -> bool {
        self.lease.claimable(now)
            && if self.kind.is_ahead() {
                beside.is_some_and(|deploy| deploy.lease.claimable(now))
            } else {
                !beside.is_some_and(|prebuild| matches!(Prebuild::of(prebuild, now), Prebuild::Held(_)))
            }
    }
}

#[cfg(test)]
#[path = "job_beside_tests.rs"]
mod tests;
