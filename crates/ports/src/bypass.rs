//! Where a project's bypass tokens are kept, as digests.

use std::future::Future;

use weft_domain::{BypassToken, ProjectId};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BypassStoreError {
    #[error(
        "the project has {0} bypass tokens, the most it may have: `weft bypass list` says when each was made, and `weft \
         bypass revoke` takes one back"
    )]
    Full(usize),
    #[error("bypass tokens are unavailable: {0}")]
    Unavailable(String),
}

/// A project's bypass tokens.
///
/// - `add` keeps a token unless its project has `most` already, which is `Full`, with how many it has. The count and the
///   write are one step: of several at once, no more are kept than fit. A project over `most` keeps every one it has.
/// - `list` returns a project's tokens, oldest first; `all` every token with its project, and `of_projects` those of
///   `all` that belong to one of `projects`, in the order `all` lists them.
/// - `revoke` says whether the project had that token; another project's token is left alone.
pub trait BypassStore: Send + Sync {
    fn add(
        &self,
        project: &ProjectId,
        token: BypassToken,
        most: usize,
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

    /// The tokens of a team's projects, for its servers' routing tables (decision 0162). This reads `all`; a store
    /// that can read only those does so instead.
    fn of_projects(
        &self,
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<Vec<(ProjectId, BypassToken)>, BypassStoreError>> + Send {
        async move {
            let mut all = self.all().await?;
            all.retain(|(project, _)| projects.contains(project));
            Ok(all)
        }
    }
}
