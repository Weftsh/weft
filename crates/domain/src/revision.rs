//! A revision: one immutable build of a project at one commit. Deploys create them; promote and rollback
//! only move the production alias between them.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::alias::{ProductionAlias, RevisionStatus};
use crate::env::EnvTarget;
use crate::hostname::newest_of_each_branch;
use crate::ids::{ProjectId, RevisionId};
use crate::names::BranchLabel;
use crate::time::Timestamp;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    pub id: RevisionId,
    pub project: ProjectId,
    /// The git branch it was built from.
    pub branch: String,
    /// Production's or a preview, decided once, when it was deployed, from its project's production branch
    /// then; its variables, its placement and whether it goes live follow from this (decision 0065).
    pub environment: EnvTarget,
    /// On production's build of a preview somebody promoted (decision 0248): that preview. Its branch is the preview's,
    /// whose name goes on reaching the branch's own builds, never this one.
    pub promoted_from: Option<RevisionId>,
    /// How many times its project had been stopped (`Project::stops`) as the request for it read the project.
    pub stops: u64,
    /// The commit, when known (a deploy from a folder has none).
    pub commit: Option<String>,
    /// The commit's whole message, when known (a push's `head_commit.message`, or what git said once a server
    /// fetched it; decision 0199). Held as [`crate::CommitNote`] holds a message; absent on older revisions and
    /// folder deploys.
    pub commit_message: Option<String>,
    pub status: RevisionStatus,
    /// Why the build failed, in the words a person needs to fix it (the end of its output); on a skipped one,
    /// what skipped it.
    pub failure: Option<String>,
    /// What its configuration asked for that Weft did not do, one line each (`vercel.json: regions: ...`).
    pub warnings: Vec<String>,
    /// What its build found it runs, once a server has built it (decision 0080).
    pub running: Option<crate::running::Running>,
    /// How its preview answered its smoke test, once its server took one (decision 0084).
    pub smoke: Option<crate::smoke::SmokeTest>,
    /// What GitHub said of it, when a push made it or it deploys again a commit a push did (decision 0142).
    pub github: Option<crate::github_ids::GitHubIds>,
    pub created_at: Timestamp,
    /// When it was removed and by whom (decision 0258): its branch's name reaches it no more, and production goes on
    /// serving it while it is what production was pointed at. Never set on production's build of a promoted preview.
    pub removed: Option<Removed>,
}

/// The removal of a deployment, which happens once (decision 0258).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    pub at: Timestamp,
    /// Who asked: a person's login, or `github` for a branch deleted there.
    pub by: String,
}

impl Removed {
    /// How long the preview of a branch deleted on GitHub stays (decision 0258): a link in a merged pull request is
    /// opened a while longer.
    pub const AFTER_ITS_BRANCH: Duration = Duration::from_secs(7 * 24 * 60 * 60);
}

/// The removal that waits for a branch deleted on GitHub (decision 0258; `waits` in `specs/tla/PreviewRemoval.tla`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingRemoval {
    /// The newest deployment it takes: one made since stays.
    pub newest: RevisionId,
    pub due: Timestamp,
}

/// When each deployment an address serves goes with its deleted branch: of `revisions` (a project's, newest first), the
/// ones their branch's address serves that a removal of `waiting`, by branch, takes. Never the one production serves
/// (`live`), nor one of the project's `production_branch`, whose removal is dropped.
pub fn going(
    waiting: &BTreeMap<String, WaitingRemoval>,
    revisions: &[Revision],
    live: Option<&RevisionId>,
    production_branch: &str,
) -> BTreeMap<RevisionId, Timestamp> {
    if waiting.is_empty() {
        return BTreeMap::new();
    }
    let goes = |revision: &Revision| {
        let removal = waiting.get(&revision.branch)?;
        let mut taken = revisions.iter().skip_while(|r| r.id != removal.newest);
        taken.any(|r| r.id == revision.id).then_some(removal.due)
    };
    newest_of_each_branch(revisions)
        .filter(|(label, r)| *label == BranchLabel::from_branch(&r.branch))
        .filter(|(_, r)| live != Some(&r.id) && r.branch != production_branch)
        .filter_map(|(_, r)| Some((r.id.clone(), goes(r)?)))
        .collect()
}

impl Revision {
    /// Whether its branch's name may reach it: ready, not removed, and not production's build of a promoted preview,
    /// which holds production's key and variables (decision 0248). The newest such one of a branch has the name.
    pub fn answers_for_its_branch(&self) -> bool {
        self.status == RevisionStatus::Ready && self.promoted_from.is_none() && self.removed.is_none()
    }

    /// Whether it is gone, for good (decision 0258; `Gone` in `specs/tla/PreviewRemoval.tla`): it was removed, and
    /// production, standing as `alias`, neither serves it nor can go back to it. Production is never pointed at it
    /// again, so its build may be deleted. Whoever points production at it reads `alias` first and the deployment after
    /// it: a removal in between moves the alias on, and their write is refused.
    pub fn gone(&self, alias: &ProductionAlias) -> bool {
        self.removed.is_some() && !alias.retains(&self.id)
    }

    /// Whether it is ready and production, standing as `alias`, is still to move to it by itself: the store keeps that a
    /// build is ready first, and production moves a moment later (`specs/tla/GoingLive.tla`). `newer`: it was deployed
    /// after the one production serves.
    pub fn going_live(&self, alias: &ProductionAlias, newer: bool) -> bool {
        self.status == RevisionStatus::Ready
            && self.environment == EnvTarget::Production
            && !self.gone(alias)
            && alias.takes(&self.id, newer)
    }

    /// The apps it runs as while production serves `live`, the one it was deployed as first: that one, whose
    /// variables it has and which its branch's name reaches, and production, while production serves it, whatever it
    /// was made as (a promoted preview, `specs/tla/Promotion.tla`). Where any of them is placed, it runs.
    pub fn runs_as(&self, live: Option<&RevisionId>) -> impl Iterator<Item = EnvTarget> + use<> {
        let own = self.environment;
        let promoted = live == Some(&self.id) && own != EnvTarget::Production;
        std::iter::once(own).chain(promoted.then_some(EnvTarget::Production))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a revision that is {from:?} cannot become {to:?}: a build finishes once")]
pub struct StatusChangeRefused {
    pub from: RevisionStatus,
    pub to: RevisionStatus,
}

/// How a build ended, as its server reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildEnd {
    Ready,
    /// Turned away by the project's own rules (decision 0068), with what turned it away.
    Skipped(String),
    /// With why, in the words a person needs to fix it.
    Failed(String),
}

impl BuildEnd {
    /// The status its revision ends in.
    pub fn status(&self) -> RevisionStatus {
        match self {
            Self::Ready => RevisionStatus::Ready,
            Self::Skipped(_) => RevisionStatus::Skipped,
            Self::Failed(_) => RevisionStatus::Failed,
        }
    }

    /// Whether its job did what it was asked: a skipped build did, since its rules said not to build it.
    pub fn succeeded(&self) -> bool {
        !matches!(self, Self::Failed(_))
    }

    /// What a failed or skipped build says.
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Ready => None,
            Self::Skipped(reason) | Self::Failed(reason) => Some(reason),
        }
    }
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
#[path = "revision_going_tests.rs"]
mod going_tests;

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

    #[test]
    fn is_gone_once_it_is_removed_and_production_cannot_go_back_to_it() {
        let id = |n: u8| RevisionId::parse(&format!("rev-{n}")).unwrap();
        let of = |n: u8, removed: bool| Revision {
            id: id(n),
            project: ProjectId::parse("prj_1").unwrap(),
            branch: "feature/x".to_owned(),
            environment: EnvTarget::Preview,
            promoted_from: None,
            stops: 0,
            commit: None,
            commit_message: None,
            status: RevisionStatus::Ready,
            failure: None,
            warnings: Vec::new(),
            running: None,
            smoke: None,
            github: None,
            created_at: Timestamp::from_millis(0),
            removed: removed.then(|| Removed { at: Timestamp::from_millis(1), by: "ana".to_owned() }),
        };
        let alias = ProductionAlias::from_parts(Some(id(2)), vec![id(1)], 10, 2, false);
        assert!(!of(1, true).gone(&alias), "a rollback goes back to it");
        assert!(!of(2, true).gone(&alias), "production serves it");
        assert!(of(3, true).gone(&alias));
        assert!(!of(3, false).gone(&alias), "nobody removed it");
    }

    #[test]
    fn a_skipped_build_did_what_it_was_asked_and_says_why() {
        let skipped = BuildEnd::Skipped("ignoreCommand exited 0".to_owned());
        assert_eq!((skipped.status(), skipped.succeeded()), (RevisionStatus::Skipped, true));
        assert_eq!(skipped.reason(), Some("ignoreCommand exited 0"));
        let failed = BuildEnd::Failed("exit 1".to_owned());
        assert_eq!(
            (failed.status(), failed.succeeded(), failed.reason()),
            (RevisionStatus::Failed, false, Some("exit 1"))
        );
        assert_eq!((BuildEnd::Ready.status(), BuildEnd::Ready.succeeded()), (RevisionStatus::Ready, true));
        assert_eq!(BuildEnd::Ready.reason(), None);
    }
}
