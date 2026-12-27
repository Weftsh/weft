//! Where the control plane keeps the agent rollout (decision 0069): one record, shared by every control plane
//! that hears agents, and changed only by compare-and-set (`specs/tla/AgentUpdate.tla`).

use std::future::Future;

use weft_domain::Rollout;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RolloutStoreError {
    #[error("the agent rollout is unavailable: {0}")]
    Unavailable(String),
}

/// The one rollout, with a revision that every save moves on.
///
/// - `current` reads the rollout and its revision, or `None` if none was ever saved: the rollout and the servers that
///   took it as one save left them, whatever is saved meanwhile.
/// - `save` keeps `rollout` only if the stored revision is still `revision` (`None`: only if none was ever
///   saved), and returns the new revision; `None` if another save came first, in which case nothing changed and
///   the caller reads again. A rollout is saved whole: the servers that took it are exactly those it holds.
pub trait RolloutStore: Send + Sync {
    fn current(&self) -> impl Future<Output = Result<Option<(Rollout, u64)>, RolloutStoreError>> + Send;

    fn save(
        &self,
        rollout: &Rollout,
        revision: Option<u64>,
    ) -> impl Future<Output = Result<Option<u64>, RolloutStoreError>> + Send;
}
