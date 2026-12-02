//! Where a project's bypass tokens are kept, as digests.

use std::future::Future;

use weft_domain::{BypassToken, ProjectId};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BypassStoreError {
    #[error("bypass tokens are unavailable: {0}")]
    Unavailable(String),
}

/// A project's bypass tokens.
///
/// - `list` returns a project's tokens, oldest first; `all` every token with its project.
/// - `revoke` says whether the project had that token; another project's token is left alone.
pub trait BypassStore: Send + Sync {
    fn add(
        &self,
        project: &ProjectId,
        token: BypassToken,
    ) -> impl Future<Output = Result<(), BypassStoreError>> + Send;

    fn revoke(
        &self,
        project: &ProjectId,
        id: &str,
    ) -> impl Future<Output = Result<bool, BypassStoreError>> + Send;

    fn list(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<BypassToken>, BypassStoreError>> + Send;

    fn all(&self) -> impl Future<Output = Result<Vec<(ProjectId, BypassToken)>, BypassStoreError>> + Send;
}
