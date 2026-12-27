//! The production alias: which revision a project's production URL serves.
//!
//! Promote moves the alias to a ready revision and remembers the one it replaced; rollback moves it back.
//! Neither rebuilds anything. Every change carries the version it was read at, so two promotes racing (two
//! merges a second apart) cannot both win: the second sees a conflict and re-reads.
//!
//! A build that finishes goes live on its own only if it is newer than what production serves, and not after a
//! rollback: a rollback holds until a person promotes something (decision 0040, `specs/tla/Deploys.tla`). Nor does one
//! that stood ready as a person promoted an older revision: they passed it over, however late its promotion is made.
//!
//! The alias keeps a bounded history for rollback. Image garbage collection must keep every revision the
//! alias `retains`, checked as each image is deleted, in the same transaction: `specs/tla/AliasSwap.tla`
//! shows a collector working from an earlier read deleting the image production serves.

use crate::ids::RevisionId;

/// Whether a revision can take traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevisionStatus {
    Building,
    Ready,
    Failed,
    /// Not built: a push the project's own rules turned away (`git.deploymentEnabled`, `ignoreCommand`;
    /// decision 0068). It never takes traffic, and what served before goes on serving.
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AliasError {
    #[error("revision {0} is not ready, so production cannot point at it")]
    NotReady(RevisionId),
    #[error("production is on revision {0} already")]
    AlreadyCurrent(RevisionId),
    #[error("there is no earlier revision to roll back to")]
    NothingToRollBackTo,
    #[error("the alias changed since it was read (read at version {read}, now {now}): read it again")]
    Conflict { read: u64, now: u64 },
}

/// How many earlier revisions the alias keeps for rollback, unless told otherwise.
pub const DEFAULT_ROLLBACK_HISTORY: usize = 10;

/// The most builds an alias remembers as passed over, the newest first: a promotion made late is of a new build.
pub const MOST_PASSED_OVER: usize = 50;

/// A project's production alias. Starts empty; points at exactly one ready revision after the first promote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductionAlias {
    current: Option<RevisionId>,
    /// Revisions production served before, oldest first, at most `keep` of them.
    previous: Vec<RevisionId>,
    keep: usize,
    version: u64,
    /// A person rolled production back, and nothing has been promoted since: finished builds wait.
    rolled_back: bool,
    /// The builds that stood ready, newer than the revision a person last promoted: they wait for a person too.
    passed_over: Vec<RevisionId>,
}

impl Default for ProductionAlias {
    fn default() -> Self {
        Self::with_history(DEFAULT_ROLLBACK_HISTORY)
    }
}

impl ProductionAlias {
    /// An empty alias that keeps `keep` earlier revisions for rollback.
    pub const fn with_history(keep: usize) -> Self {
        Self {
            current: None,
            previous: Vec::new(),
            keep,
            version: 0,
            rolled_back: false,
            passed_over: Vec::new(),
        }
    }

    /// An alias as a store kept it. `previous` is oldest first and is trimmed to `keep`.
    pub fn from_parts(
        current: Option<RevisionId>,
        mut previous: Vec<RevisionId>,
        keep: usize,
        version: u64,
        rolled_back: bool,
    ) -> Self {
        let excess = previous.len().saturating_sub(keep);
        previous.drain(..excess);
        Self { current, previous, keep, version, rolled_back, passed_over: Vec::new() }
    }

    /// The same alias, with the builds a person passed over as they promoted what it serves, newest first.
    #[must_use]
    pub fn passing_over(mut self, builds: impl IntoIterator<Item = RevisionId>) -> Self {
        self.passed_over = builds.into_iter().take(MOST_PASSED_OVER).collect();
        self
    }

    /// The builds that wait for a person because one was promoted over them, newest first.
    pub fn passed_over(&self) -> &[RevisionId] {
        &self.passed_over
    }

    /// Whether a person rolled production back and nothing has been promoted since, so builds that finish
    /// wait for a person to promote one.
    pub const fn rolled_back(&self) -> bool {
        self.rolled_back
    }

    /// The revisions production served before, oldest first.
    pub fn previous(&self) -> &[RevisionId] {
        &self.previous
    }

    /// How many earlier revisions it keeps.
    pub const fn keep(&self) -> usize {
        self.keep
    }

    /// Whether `revision`'s image must be kept: production serves it, or a rollback could return to it.
    pub fn retains(&self, revision: &RevisionId) -> bool {
        self.current.as_ref() == Some(revision) || self.previous.contains(revision)
    }

    pub fn current(&self) -> Option<&RevisionId> {
        self.current.as_ref()
    }

    /// The revision a rollback would return to.
    pub fn rollback_target(&self) -> Option<&RevisionId> {
        self.previous.last()
    }

    /// Bumped by every change; pass it back to `promote` and `rollback`.
    pub const fn version(&self) -> u64 {
        self.version
    }

    /// Moves its version on and nothing else, so whoever read it before is refused their write and reads again: what they
    /// read of the deployments no longer holds (`specs/tla/PreviewRemoval.tla`, "unnoticed").
    pub const fn move_on(&mut self) {
        self.version += 1;
    }

    /// A person points production at `revision`: any ready one, older or newer. A rollback stops holding, and what was
    /// passed over before is forgotten: `passing_over` says what this passes over.
    pub fn promote(
        &mut self,
        revision: &RevisionId,
        status: RevisionStatus,
        read_at: u64,
    ) -> Result<(), AliasError> {
        self.check_version(read_at)?;
        if status != RevisionStatus::Ready {
            return Err(AliasError::NotReady(revision.clone()));
        }
        if self.current.as_ref() == Some(revision) {
            return Err(AliasError::AlreadyCurrent(revision.clone()));
        }
        self.move_to(revision);
        self.rolled_back = false;
        self.passed_over.clear();
        Ok(())
    }

    /// A person asked for a build that is still to be made, production's of a preview (decision 0248). Production goes on
    /// serving what it serves; a rollback stops holding, and what was passed over before is forgotten: `passing_over`
    /// says what this passes over.
    pub fn await_build(&mut self, read_at: u64) -> Result<(), AliasError> {
        self.check_version(read_at)?;
        self.rolled_back = false;
        self.passed_over.clear();
        self.version += 1;
        Ok(())
    }

    /// A build of the production branch finished ready: it goes live if it was deployed after the revision
    /// production serves (`newer`, judged against this alias as read), production was not rolled back, and no person
    /// passed over it.
    /// Returns whether it went live; one that did not stays a ready deployment a person may promote.
    pub fn promote_finished(
        &mut self,
        revision: &RevisionId,
        status: RevisionStatus,
        newer: bool,
        read_at: u64,
    ) -> Result<bool, AliasError> {
        self.check_version(read_at)?;
        if status != RevisionStatus::Ready {
            return Err(AliasError::NotReady(revision.clone()));
        }
        let goes = self.takes(revision, newer);
        if goes {
            self.move_to(revision);
        }
        Ok(goes)
    }

    /// Whether the newer ones end at `build` in a project's deployments, the newest first: production serves it, or it is
    /// the oldest of as many passed over as are remembered. One before that may have been passed over too, and forgotten:
    /// it waits for a person as they do.
    pub fn ends_newer(&self, build: &RevisionId) -> bool {
        let full = self.passed_over.len() >= MOST_PASSED_OVER;
        self.current.as_ref() == Some(build) || (full && self.passed_over.last() == Some(build))
    }

    /// Whether production goes to `revision` by itself, a build of it that finished ready, as `promote_finished` says.
    pub(crate) fn takes(&self, revision: &RevisionId, newer: bool) -> bool {
        let serving = self.current.as_ref() == Some(revision);
        let waits = self.rolled_back || self.passed_over.contains(revision);
        !serving && !waits && (self.current.is_none() || newer)
    }

    /// Moves production back to the revision it served before, and returns it. It holds there: builds that
    /// finish wait until a person promotes one.
    pub fn rollback(&mut self, read_at: u64) -> Result<RevisionId, AliasError> {
        self.check_version(read_at)?;
        let target = self.previous.last().cloned().ok_or(AliasError::NothingToRollBackTo)?;
        self.rollback_to(&target, read_at)?;
        Ok(target)
    }

    /// Moves production back to `target`, one it served before, as `rollback` does. Those it served since are
    /// forgotten: production may serve none of them again (decision 0248).
    pub fn rollback_to(&mut self, target: &RevisionId, read_at: u64) -> Result<(), AliasError> {
        self.check_version(read_at)?;
        let at = self.previous.iter().rposition(|r| r == target).ok_or(AliasError::NothingToRollBackTo)?;
        self.previous.truncate(at);
        self.current = Some(target.clone());
        self.rolled_back = true;
        self.version += 1;
        Ok(())
    }

    fn move_to(&mut self, revision: &RevisionId) {
        if let Some(replaced) = self.current.replace(revision.clone()) {
            self.previous.push(replaced);
            let excess = self.previous.len().saturating_sub(self.keep);
            self.previous.drain(..excess);
        }
        self.version += 1;
    }

    const fn check_version(&self, read_at: u64) -> Result<(), AliasError> {
        if read_at == self.version {
            Ok(())
        } else {
            Err(AliasError::Conflict { read: read_at, now: self.version })
        }
    }
}

#[cfg(test)]
#[path = "alias_tests.rs"]
mod tests;
