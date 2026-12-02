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

/// Fetches `repo` at `branch` (or exactly `commit`) into the empty directory `into`.
pub trait Source {
    fn fetch(
        &self,
        repo: &RepoRef,
        branch: &str,
        commit: Option<&str>,
        into: &Path,
    ) -> Result<(), SourceError>;
}
