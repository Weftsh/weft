//! Where the control plane keeps what each server's agent last told it.

use std::future::Future;

use std::collections::BTreeSet;

use weft_domain::{Placement, ServerConnection, ServerId, ServerLabel, ServerRecord, Standing, Timestamp};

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
///   project and environment) has none and its server stands active (one never seen counts as active), and
///   returns the placement the app has afterwards, whichever won, or `None` if it has none.
///   `placements` lists them all, by project, then environment by name.
/// - `stand` and `retire` are the autoscaler's compare-and-sets (`specs/tla/Autoscaler.tla`): `stand` moves a
///   server from one standing to another only if it stands as `from` and, with `keep_one_active`, another
///   server stays active; `retire` moves a draining server on which no app is placed to retired. Each says
///   whether it did. An agent's call (`seen`) never changes a server's standing.
/// - `bury` gives up on a server whose agent never called in (`specs/tla/ServerLifecycle.tla`): it writes a
///   record for it, retired, only if there is none, and says whether it did. An agent that calls in first keeps
///   its server; one that calls in after finds it retired, and nothing is placed on it.
/// - `label` sets what a server takes (a new server takes everything), and says whether there was such a
///   server; an agent's call never changes its labels either.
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

    fn place(
        &self,
        placement: Placement,
    ) -> impl Future<Output = Result<Option<Placement>, ServerStoreError>> + Send;

    fn stand(
        &self,
        server: &ServerId,
        from: Standing,
        to: Standing,
        keep_one_active: bool,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn retire(&self, server: &ServerId) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn bury(
        &self,
        server: &ServerId,
        now: Timestamp,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn label(
        &self,
        server: &ServerId,
        labels: BTreeSet<ServerLabel>,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn placements(&self) -> impl Future<Output = Result<Vec<Placement>, ServerStoreError>> + Send;
}
