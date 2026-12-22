//! The deployments that ended, for their teams to be told.

use weft_domain::{Job, JobId, Revision};

/// Deployments that ended: as their server reported, or with nobody reporting it, their server quiet on every attempt,
/// their prebuild failed, or the control plane that took the report stopped. Whoever found it is the only one to hear
/// of it, so letting go of them unread is a warning the gates refuse. The queue holds their builds until their teams
/// are told (`Builds::let_go`): whoever found it may stop first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[must_use = "their teams are told of them: no report will"]
pub struct Ended(pub Vec<Revision>, pub(crate) Vec<JobId>);

impl Ended {
    /// `revision`, which ended with its build `job`.
    pub fn of(job: &Job, revision: Revision) -> Self {
        let mut ended = Self::default();
        ended.add(job, revision);
        ended
    }

    pub(crate) fn add(&mut self, job: &Job, revision: Revision) {
        self.0.push(revision);
        self.1.push(job.id.clone());
    }
}
