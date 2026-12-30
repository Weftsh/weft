//! Which files of a repository changed between two of its commits, as the code host tells it: what a push is held
//! against, to see whether a project's own files are among them.

use std::future::Future;

use weft_domain::{RepoRef, RepoToken, check_commit};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RepoChangesError {
    #[error("the code host refused: {0}")]
    Refused(String),
    #[error("the code host is unavailable: {0}")]
    Unavailable(String),
}

/// What the files are compared with.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChangesBase {
    /// A commit, by its full id.
    Commit(String),
    /// The tip of a branch, by its name: never a commit or a tag of the same name.
    Branch(String),
}

impl ChangesBase {
    /// Refuses a question a code host could take for another one: a commit that is no full id, or a branch with `..` in
    /// it, which git allows none to have and which parts the two sides of a comparison.
    pub fn check_with(&self, head: &str) -> Result<(), RepoChangesError> {
        let base = match self {
            Self::Commit(id) => check_commit(id),
            Self::Branch(name) if name.is_empty() || name.contains("..") => {
                return Err(RepoChangesError::Refused(format!("`{name}` is not a branch name git allows")));
            }
            Self::Branch(_) => Ok(()),
        };
        base.and_then(|()| check_commit(head)).map_err(|e| RepoChangesError::Refused(e.to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangedFiles {
    /// Every one of them, from the top of the repository. A file that moved is there under both its names.
    All(Vec<String>),
    /// More than the code host lists, so none is named: a list is always whole.
    TooManyToSay,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changes {
    /// What changed since the base, or since the two parted when the base is not in the head's history.
    pub files: ChangedFiles,
    /// Whether the base is in the head's history, or is the head itself.
    pub base_in_history: bool,
}

/// The changes between two commits of a repository.
///
/// - `between` says what changed from `base` to the commit `head` (its full id). What it cannot tell is an error, never an
///   empty list, and no error holds any of the repository's code. What `ChangesBase::check_with` refuses is not asked.
/// - `holding` is the same code host asked by whoever holds `token` (decision 0045). With none, it is asked as anyone
///   may, which is enough for a public repository.
pub trait RepoChanges: Send + Sync {
    fn between(
        &self,
        repo: &RepoRef,
        base: &ChangesBase,
        head: &str,
    ) -> impl Future<Output = Result<Changes, RepoChangesError>> + Send;

    #[must_use]
    fn holding(&self, token: &RepoToken) -> Self
    where
        Self: Sized;
}
