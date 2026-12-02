//! Where the control plane keeps what each server's agent last told it.

use std::future::Future;

use weft_domain::{Placement, ServerConnection, ServerId, ServerRecord, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ServerStoreError {
    #[error("the server registry is unavailable: {0}")]
    Unavailable(String),
}

/// Servers, by id.
///
/// - `seen` records an agent's call: a new server is added, a known one gets its version, memory and last
///   contact updated (its first contact is kept).
/// - `list` returns every server, sorted by id.
/// - `connect` keeps a server connected over SSH but not installed yet (decision 0016); `connections`
///   lists them by id, and `connection` finds one.
/// - `pin_host_key` keeps the key the server presented on its first SSH connection, which every later
///   connection is held to. Pinning a server that was never connected does nothing.
/// - `place` is a compare-and-set (`specs/tla/Placement.tla`): it records the placement only if the app (its
///   project and environment) has none, and returns the placement the app has afterwards, whichever won.
///   `placements` lists them all, by project, then environment by name.
pub trait ServerStore: Send + Sync {
    fn seen(
        &self,
        server: &ServerId,
        agent_version: &str,
        memory_mb: Option<u64>,
        now: Timestamp,
    ) -> impl Future<Output = Result<(), ServerStoreError>> + Send;

    fn list(&self) -> impl Future<Output = Result<Vec<ServerRecord>, ServerStoreError>> + Send;

    fn connect(
        &self,
        connection: ServerConnection,
    ) -> impl Future<Output = Result<(), ServerStoreError>> + Send;

    fn connections(&self) -> impl Future<Output = Result<Vec<ServerConnection>, ServerStoreError>> + Send;

    fn connection(
        &self,
        server: &ServerId,
    ) -> impl Future<Output = Result<Option<ServerConnection>, ServerStoreError>> + Send;

    fn pin_host_key(
        &self,
        server: &ServerId,
        host_key: &str,
    ) -> impl Future<Output = Result<(), ServerStoreError>> + Send;

    fn place(&self, placement: Placement)
    -> impl Future<Output = Result<Placement, ServerStoreError>> + Send;

    fn placements(&self) -> impl Future<Output = Result<Vec<Placement>, ServerStoreError>> + Send;
}
