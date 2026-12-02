//! The production alias: which revision a project's production URL serves.
//!
//! Promote moves the alias to a ready revision and remembers the one it replaced; rollback moves it back.
//! Neither rebuilds anything. Every change carries the version it was read at, so two promotes racing (two
//! merges a second apart) cannot both win: the second sees a conflict and re-reads.

use crate::ids::RevisionId;

/// Whether a revision can take traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevisionStatus {
    Building,
    Ready,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AliasError {
    #[error("revision {0} is not ready, so production cannot point at it")]
    NotReady(RevisionId),
    #[error("production already serves revision {0}")]
    AlreadyCurrent(RevisionId),
    #[error("there is no earlier revision to roll back to")]
    NothingToRollBackTo,
    #[error("the alias changed since it was read (read at version {read}, now {now}): read it again")]
    Conflict { read: u64, now: u64 },
}

/// A project's production alias. Starts empty; points at exactly one ready revision after the first promote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProductionAlias {
    current: Option<RevisionId>,
    /// Revisions production served before, oldest first.
    previous: Vec<RevisionId>,
    version: u64,
}

impl ProductionAlias {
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
        if let Some(replaced) = self.current.replace(revision.clone()) {
            self.previous.push(replaced);
        }
        self.version += 1;
        Ok(())
    }

    /// Moves production back to the revision it served before, and returns it.
    pub fn rollback(&mut self, read_at: u64) -> Result<RevisionId, AliasError> {
        self.check_version(read_at)?;
        let target = self.previous.pop().ok_or(AliasError::NothingToRollBackTo)?;
        self.current = Some(target.clone());
        self.version += 1;
        Ok(target)
    }

    const fn check_version(&self, read_at: u64) -> Result<(), AliasError> {
        if read_at == self.version {
            Ok(())
        } else {
            Err(AliasError::Conflict {
                read: read_at,
                now: self.version,
            })
        }
    }
}

#[cfg(test)]
#[path = "alias_tests.rs"]
mod tests;
