//! What a change to a project's variables deploys again (decision 0109): each environment it touches gets a new
//! revision of the code it runs, built with the values as they are now, as Heroku makes a new release when a
//! config var changes. Production's is the newest deploy of its branch (so a change made while a push builds
//! never brings older code back; a promoted preview's build is production's too), or, while production is rolled back, the one it serves. Each preview's is its
//! branch's newest deploy, for previews deployed in the last [`PREVIEWS_WITHIN`]: an older one takes the new values
//! at its next deploy. A branch whose preview was removed is left out (decision 0258). A deploy without a commit (a folder's)
//! cannot be made again from here, and says so.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use crate::alias::RevisionStatus;
use crate::env::EnvTarget;
use crate::ids::RevisionId;
use crate::revision::Revision;
use crate::time::Timestamp;

/// How recently a preview must have been deployed for a change to its variables to deploy it again.
pub const PREVIEWS_WITHIN: Duration = Duration::from_secs(14 * 24 * 60 * 60);

/// One deploy to make: `branch` at `commit`, which builds with the values as they are now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redeploy {
    pub environment: EnvTarget,
    pub branch: String,
    pub commit: String,
    /// The preview production's is a build of, where that is what it serves (decision 0248).
    pub promoted_from: Option<RevisionId>,
}

impl Redeploy {
    /// What is said of it where its branch was deleted.
    pub fn kept_as_its_branch_goes(self) -> Kept {
        Kept { environment: self.environment, branch: self.branch, because: KeptBecause::BranchDeleted }
    }
}

/// Why something that runs the old values is not deployed again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptBecause {
    /// Its newest deploy has no commit to build again: a folder's, or one that never found its commit.
    NoCommit,
    /// Production's branch is another now, which has not been deployed.
    BranchChanged { now: String },
    /// Its branch was deleted on GitHub, and its removal waits (decision 0258): nothing would ever take a new one.
    BranchDeleted,
}

/// Something that runs the old values and is not deployed again, with why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub environment: EnvTarget,
    pub branch: String,
    pub because: KeptBecause,
}

impl std::fmt::Display for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = match self.environment {
            EnvTarget::Production => "Production".to_owned(),
            EnvTarget::Preview => format!("The preview of {}", self.branch),
        };
        match &self.because {
            KeptBecause::NoCommit => write!(
                f,
                "{what} was deployed without a commit (from a folder, say), so it cannot be built again from here: \
                 deploy it again to take the new values"
            ),
            KeptBecause::BranchChanged { now } => write!(
                f,
                "{what} serves {}, and its branch is {now} now: deploy {now} to take the new values",
                self.branch
            ),
            KeptBecause::BranchDeleted => write!(
                f,
                "{what} keeps the old values: its branch was deleted on GitHub, which removes it within 7 days. A push \
                 of {} keeps it, and a new commit takes the new values",
                self.branch
            ),
        }
    }
}

/// What a change to the variables of `targets` deploys again, and what it leaves on the old values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Redeploys {
    pub deploy: Vec<Redeploy>,
    pub kept: Vec<Kept>,
}

/// What production serves and whether it was rolled back, and the branch it deploys from.
#[derive(Debug, Clone, Copy)]
pub struct Production<'a> {
    pub serves: Option<&'a RevisionId>,
    pub rolled_back: bool,
    pub branch: &'a str,
}

/// What a change to the variables of `targets` deploys again, among a project's `revisions`, at `now`.
pub fn redeploys(
    revisions: &[Revision],
    production: Production<'_>,
    targets: &[EnvTarget],
    now: Timestamp,
) -> Redeploys {
    let mut found = Redeploys::default();
    let built = |r: &&Revision| r.status != RevisionStatus::Skipped;
    if targets.contains(&EnvTarget::Production) {
        let serving = production.serves.and_then(|id| revisions.iter().find(|r| &r.id == id));
        // One made as a preview, promoted before decision 0248, is production's while it serves it, and so is one
        // removed since its branch was the production branch.
        let its = |r: &&Revision| {
            Some(&r.id) == production.serves
                || (r.environment == EnvTarget::Production && r.removed.is_none())
        };
        let newest = newest(revisions.iter().filter(built).filter(its));
        let chosen = if production.rolled_back { serving } else { newest.or(serving) };
        if let Some(revision) = chosen {
            let promoted = revision.promoted_from.is_some() || revision.environment == EnvTarget::Preview;
            if promoted || revision.branch == production.branch {
                found.add(revision, EnvTarget::Production);
            } else {
                found.kept.push(Kept {
                    environment: EnvTarget::Production,
                    branch: revision.branch.clone(),
                    because: KeptBecause::BranchChanged { now: production.branch.to_owned() },
                });
            }
        }
    }
    if targets.contains(&EnvTarget::Preview) {
        let mut branches: BTreeMap<&str, Vec<&Revision>> = BTreeMap::new();
        for revision in revisions.iter().filter(built).filter(|r| r.environment == EnvTarget::Preview) {
            branches.entry(revision.branch.as_str()).or_default().push(revision);
        }
        let since = now.minus(PREVIEWS_WITHIN);
        for (branch, deploys) in branches {
            let Some(revision) = newest(deploys.into_iter()) else { continue };
            // A preview of what is production's branch now is production: its deploy would be production's.
            let is_preview = branch != production.branch && revision.removed.is_none();
            if is_preview && revision.created_at >= since {
                found.add(revision, EnvTarget::Preview);
            }
        }
    }
    found
}

impl Redeploys {
    /// Keeps the previews of `deleted`, the branches whose removal waits, on the old values.
    #[must_use]
    pub fn but_of(mut self, deleted: &BTreeSet<String>) -> Self {
        let goes = |r: &Redeploy| r.environment == EnvTarget::Preview && deleted.contains(&r.branch);
        let (kept, deploy) = self.deploy.into_iter().partition(goes);
        self.deploy = deploy;
        self.kept.extend(Vec::into_iter(kept).map(Redeploy::kept_as_its_branch_goes));
        self
    }

    fn add(&mut self, revision: &Revision, environment: EnvTarget) {
        let own = (revision.environment != environment).then(|| revision.id.clone());
        match &revision.commit {
            Some(commit) => self.deploy.push(Redeploy {
                environment,
                branch: revision.branch.clone(),
                commit: commit.clone(),
                promoted_from: revision.promoted_from.clone().or(own),
            }),
            None => self.kept.push(Kept {
                environment,
                branch: revision.branch.clone(),
                because: KeptBecause::NoCommit,
            }),
        }
    }
}

/// The newest of `revisions`, by when each was deployed, then by id.
fn newest<'a>(revisions: impl Iterator<Item = &'a Revision>) -> Option<&'a Revision> {
    revisions.max_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.id.as_str().cmp(b.id.as_str())))
}

#[cfg(test)]
#[path = "redeploys_tests.rs"]
mod tests;
