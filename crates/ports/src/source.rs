//! Getting a repository's code onto the server that builds it.

use std::path::Path;

use weft_domain::{RepoRef, RepoToken};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    #[error(
        "{0} was not found: check the branch, and that Weft's GitHub App reads it if it is private (`weft github repos`)"
    )]
    NotFound(String),
    #[error("fetching the code failed: {0}")]
    Failed(String),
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
    ) -> Result<String, SourceError>;
}
