//! That a team stopped its app: production, previews, workers, crons and background jobs, until it is started again.

use std::collections::BTreeSet;

use crate::ids::{RevisionId, ServerId};
use crate::names::ProjectSlug;
use crate::project::Project;
use crate::revision::Revision;
use crate::time::Timestamp;

/// One stop of a project, kept for as long as the project is stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    /// Which of the project's stops it is: one more at each, so that a server's word about an earlier one is not taken
    /// for this one's. Zero, which no stop has, where it cannot be read.
    pub number: u64,
    /// Who stopped it, as the activity log names them.
    pub by: String,
    pub at: Timestamp,
    /// The deploy that starts the project when it goes live, if one was asked for since.
    pub starts_with: Option<RevisionId>,
    /// The servers that have not yet said that nothing of the project runs on them.
    pub waits: BTreeSet<ServerId>,
}

/// What came of stopping a team's project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stopping {
    /// The team has no project of that name.
    NoProject,
    /// It was stopped, with no deploy to start it: only the number moved, so that none asked for before this starts it.
    Again(Stop),
    /// It is stopped, and every server of the team is asked.
    Stopped(Stop),
}

/// Why a deploy may not go live because its project was stopped.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PassedByStop {
    #[error(
        "{0} was stopped after this deploy was asked for, so it does not go live: deploy again to have it"
    )]
    AskedBefore(ProjectSlug),
    #[error(
        "{0} is stopped, and this deploy is not the one that starts it, so it does not go live: deploy again to have it"
    )]
    StartsNothing(ProjectSlug),
}

impl Project {
    /// Whether `deploy`, one of its own, may go live as far as stops go (`Passed` in `specs/tla/ProjectStop.tla`): only one
    /// asked for since the last stop, also once the project runs again, and while it is stopped only the one to start it.
    pub fn lets_go_live(&self, deploy: &Revision) -> Result<(), PassedByStop> {
        if deploy.stops != self.stops {
            return Err(PassedByStop::AskedBefore(self.name.clone()));
        }
        match &self.stopped {
            Some(stop) if stop.starts_with.as_ref() != Some(&deploy.id) => {
                Err(PassedByStop::StartsNothing(self.name.clone()))
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
#[path = "project_stop_tests.rs"]
mod tests;
