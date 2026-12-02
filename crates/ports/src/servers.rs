//! Where the control plane keeps what each server's agent last told it.

use std::future::Future;

use weft_domain::{ServerId, ServerRecord, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ServerStoreError {
    #[error("the server registry is unavailable: {0}")]
    Unavailable(String),
}

/// Servers, by id.
///
/// - `seen` records an agent's call: a new server is added, a known one gets its version and last contact
///   updated (its first contact is kept).
/// - `list` returns every server, sorted by id.
pub trait ServerStore: Send + Sync {
    fn seen(
        &self,
        server: &ServerId,
        agent_version: &str,
        now: Timestamp,
    ) -> impl Future<Output = Result<(), ServerStoreError>> + Send;

    fn list(&self) -> impl Future<Output = Result<Vec<ServerRecord>, ServerStoreError>> + Send;
}
