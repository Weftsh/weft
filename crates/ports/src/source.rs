//! Getting a repository's code onto the server that builds it.

use std::path::Path;

use weft_domain::RepoRef;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    #[error("{0} was not found, or this server may not read it")]
    NotFound(String),
    #[error("fetching the code failed: {0}")]
    Failed(String),
}

/// Fetches `repo` at `branch` (or exactly `commit`) into the empty directory `into`, and says which commit that
/// was: a deploy of a branch is built from whatever its newest commit is, and the revision keeps it, so the same
/// code can be built again on another server.
pub trait Source {
    fn fetch(
        &self,
        repo: &RepoRef,
        branch: &str,
        commit: Option<&str>,
        into: &Path,
    ) -> Result<String, SourceError>;
}
