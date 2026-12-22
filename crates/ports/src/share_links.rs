//! Where the control plane keeps the share links each project's team made, so one can be stopped alone (decision
//! 0186).

use std::future::Future;

use weft_domain::{ProjectId, ShareLinkRecord, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShareLinkStoreError {
    #[error(
        "the project has {0} share links that work or ran out in the last day, the most it may have: send one it has \
         again, or make more once some have run out (`weft share-links list` says when)"
    )]
    Full(usize),
    #[error("share links are unavailable: {0}")]
    Unavailable(String),
}

/// The share links of each project.
///
/// - `add` keeps a new link's record under its project, unless the project has `most.0` links that run out after `most.1`,
///   which is `Full`, with how many it has. The count and the write are one step: of several at once, no more are kept
///   than fit.
/// - `list` returns the project's links that run out after `ends_after`, newest first (by when they were made, then
///   by id).
/// - `revoke` revokes the project's link `id`, by `by` at `at`, unless it already was, and returns the link as it
///   then stands: `None` when the project has no such link (another project's is left alone). The first revocation
///   stands, however many are asked for at once.
/// - `revoked` returns, for those of `projects` that have any, the ids of their revoked links that run out after
///   `ends_after`, for their servers' routing tables, ordered by project and id.
pub trait ShareLinkStore: Send + Sync {
    fn add(
        &self,
        project: &ProjectId,
        link: ShareLinkRecord,
        most: (usize, Timestamp),
    ) -> impl Future<Output = Result<(), ShareLinkStoreError>> + Send;

    fn list(
        &self,
        project: &ProjectId,
        ends_after: Timestamp,
    ) -> impl Future<Output = Result<Vec<ShareLinkRecord>, ShareLinkStoreError>> + Send;

    fn revoke(
        &self,
        project: &ProjectId,
        id: &str,
        by: &str,
        at: Timestamp,
    ) -> impl Future<Output = Result<Option<ShareLinkRecord>, ShareLinkStoreError>> + Send;

    fn revoked(
        &self,
        projects: &[ProjectId],
        ends_after: Timestamp,
    ) -> impl Future<Output = Result<Vec<(ProjectId, String)>, ShareLinkStoreError>> + Send;
}
