//! Where the control plane keeps how many times each project's production key was rotated, and the generation each
//! revision was given, so a leaked key is stopped alone and every copy of a revision holds the same key (decision
//! 0187).

use std::future::Future;

use weft_domain::{ProductionKey, ProjectId, RevisionId, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AppKeyStoreError {
    #[error("app keys are unavailable: {0}")]
    Unavailable(String),
}

/// Each project's production key, and the generation each of its revisions was given.
///
/// - `production` returns the project's: generation 0, never rotated, until `rotate` is first called for it.
/// - `rotate` moves the project's generation on by one, by `by` at `at`, and returns it as it then stands: of many
///   asked at once, each moves it on once.
/// - `give` records `generation` for the project's `revision` unless one is recorded already, and returns the one
///   recorded, so of many builds of a revision, however they interleave, every one is given the same.
/// - `given` returns the generation recorded for the project's `revision`, if any.
pub trait AppKeyStore: Send + Sync {
    fn production(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<ProductionKey, AppKeyStoreError>> + Send;

    fn rotate(
        &self,
        project: &ProjectId,
        by: &str,
        at: Timestamp,
    ) -> impl Future<Output = Result<ProductionKey, AppKeyStoreError>> + Send;

    fn give(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        generation: u32,
    ) -> impl Future<Output = Result<u32, AppKeyStoreError>> + Send;

    fn given(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> impl Future<Output = Result<Option<u32>, AppKeyStoreError>> + Send;
}
