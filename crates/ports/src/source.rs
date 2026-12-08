//! Getting a repository's code onto the server that builds it.

use std::path::Path;

use weft_domain::{CommitNote, RepoRef, RepoToken};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    #[error(
        "{0} was not found: check the branch, and that Weft's GitHub App reads it if it is private (`weft github repos`)"
    )]
    NotFound(String),
    #[error("fetching the code failed: {0}")]
    Failed(String),
}

/// What a fetch put in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    /// The commit: empty for a source with no commit to name.
    pub commit: String,
    /// What that commit says of itself, read before anything else runs in its checkout: none where there is no
    /// commit, or it would not read (decision 0141).
    pub note: Option<CommitNote>,
}

impl Fetched {
    /// A fetch of `commit` that says nothing more of it.
    pub fn commit(commit: impl Into<String>) -> Self {
        Self { commit: commit.into(), note: None }
    }
}

/// Fetches `repo` at `branch` (or exactly `commit`) into the empty directory `into`, and says which commit that
/// was: a deploy of a branch is built from whatever its newest commit is, and the revision keeps it, so the same
/// code can be built again on another server. A private repository is read with `token`, which GitHub gave for
/// that repository alone (decision 0045); it is never written where the build, or anyone, can read it. A source
/// with no commit to name (a folder uploaded to deploy, decision 0096) says so with an empty string, and the build
/// reports none.
pub trait Source {
    fn fetch(
        &self,
        repo: &RepoRef,
        branch: &str,
        commit: Option<&str>,
        token: Option<&RepoToken>,
        into: &Path,
    ) -> Result<Fetched, SourceError>;
}
