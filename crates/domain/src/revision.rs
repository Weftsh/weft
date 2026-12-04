//! A revision: one immutable build of a project at one commit. Deploys create them; promote and rollback
//! only move the production alias between them.

use crate::alias::RevisionStatus;
use crate::ids::{ProjectId, RevisionId};
use crate::time::Timestamp;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    pub id: RevisionId,
    pub project: ProjectId,
    /// The git branch it was built from.
    pub branch: String,
    /// Production's or a preview, decided once, when it was deployed, from its project's production branch
    /// then; its variables, its placement and whether it goes live follow from this (decision 0065).
    pub environment: crate::env::EnvTarget,
    /// The commit, when known (a deploy from a folder has none).
    pub commit: Option<String>,
    pub status: RevisionStatus,
    /// Why the build failed, in the words a person needs to fix it (the end of its output); on a skipped one,
    /// what skipped it.
    pub failure: Option<String>,
    /// What its configuration asked for that Weft did not do, one line each (`vercel.json: regions: ...`).
    pub warnings: Vec<String>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a revision that is {from:?} cannot become {to:?}: a build finishes once")]
pub struct StatusChangeRefused {
    pub from: RevisionStatus,
    pub to: RevisionStatus,
}

impl RevisionStatus {
    /// A build finishes once: `Building` becomes `Ready`, `Failed` or `Skipped`, and nothing changes after that.
    pub fn finish(self, to: Self) -> Result<Self, StatusChangeRefused> {
        match (self, to) {
            (Self::Building, Self::Ready | Self::Failed | Self::Skipped) => Ok(to),
            _ => Err(StatusChangeRefused { from: self, to }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finishes_a_build_once() {
        assert_eq!(RevisionStatus::Building.finish(RevisionStatus::Ready), Ok(RevisionStatus::Ready));
        assert_eq!(RevisionStatus::Building.finish(RevisionStatus::Failed), Ok(RevisionStatus::Failed));
        assert!(RevisionStatus::Ready.finish(RevisionStatus::Failed).is_err());
        assert!(RevisionStatus::Failed.finish(RevisionStatus::Ready).is_err());
        assert_eq!(RevisionStatus::Building.finish(RevisionStatus::Skipped), Ok(RevisionStatus::Skipped));
        assert!(RevisionStatus::Skipped.finish(RevisionStatus::Ready).is_err());
        assert!(RevisionStatus::Ready.finish(RevisionStatus::Skipped).is_err());
        assert!(RevisionStatus::Building.finish(RevisionStatus::Building).is_err());
    }
}
