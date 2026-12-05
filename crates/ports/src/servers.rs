//! Where the control plane keeps what each server's agent last told it.

use std::future::Future;

use std::collections::BTreeSet;

use weft_domain::{
    AgentReport, ConnectionKey, Placement, ServerConnection, ServerId, ServerLabel, ServerRecord, Standing,
    TeamId, Timestamp,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ServerStoreError {
    #[error("the server registry is unavailable: {0}")]
    Unavailable(String),
}

/// Servers, by id, each a team's (decision 0041).
///
/// - `seen` records an agent's call for a server of `team`: a new server is added as that team's, a known
///   one of that team gets its version, memory, address and last contact updated (its first contact is kept). A known
///   server of another team is left as it is, and `seen` says `false`: an agent never takes over another
///   team's server.
/// - `list` returns a team's servers, sorted by id. `fleet` returns every team's servers that called in at
///   `since` or later and are not retired, sorted by id: what an agent rollout counts (decision 0069), and only the
///   operator's.
/// - `connect` keeps a server connected over SSH but not installed yet (decision 0016), as its team's;
///   `connections` lists a team's by id, and `connection` finds one of a team's; `disconnect` forgets one of a
///   team's, the key Weft made for it with it, and says whether there was one.
/// - `pin_host_key` keeps the key the server presented on its first SSH connection, which every later
///   connection is held to. Pinning a server that was never connected does nothing.
/// - `swap_key` replaces the SSH key one of a team's connections holds with `to` (or none), only if it still
///   holds the key whose public half is `from` (or none), and says whether it did: a compare-and-set, so of two
///   rotations, or a rotation and a revocation, one wins (`specs/tla/SshKey.tla`).
/// - `place` is a compare-and-set (`specs/tla/Placement.tla`): it records the placement only if the app (its
///   project and environment) has none and its server stands active (one never seen counts as active), and
///   returns the placement the app has afterwards, whichever won, or `None` if it has none.
///   `placements` lists them all, by project, then environment by name.
/// - `stand` and `retire` are the autoscaler's compare-and-sets (`specs/tla/Autoscaler.tla`): `stand` moves a
///   server from one standing to another only if it stands as `from` and, with `keep_one_active`, another
///   server of the same team stays active; `retire` moves a draining server on which no app is placed, and that no
///   move in flight leaves or takes (`MoveStore`), to retired. Each says whether it did. An agent's call (`seen`)
///   never changes a server's standing.
/// - `bury` gives up on a server whose agent never called in (`specs/tla/ServerLifecycle.tla`): it writes a
///   record for it, retired and its team's, only if there is none, and says whether it did. An agent that calls in first keeps
///   its server; one that calls in after finds it retired, and nothing is placed on it.
/// - `label` sets what one of a team's servers takes (a new server takes everything), and says whether the
///   team had such a server; an agent's call never changes its labels either.
/// - `retired` says whether a server is retired (removed, destroyed or buried): its key reaches nothing from then
///   on. A server with no record is not.
pub trait ServerStore: Send + Sync {
    fn seen(
        &self,
        server: &ServerId,
        team: &TeamId,
        report: &AgentReport,
        now: Timestamp,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn list(&self, team: &TeamId)
    -> impl Future<Output = Result<Vec<ServerRecord>, ServerStoreError>> + Send;

    fn fleet(
        &self,
        since: Timestamp,
    ) -> impl Future<Output = Result<Vec<ServerRecord>, ServerStoreError>> + Send;

    fn connect(
        &self,
        connection: ServerConnection,
    ) -> impl Future<Output = Result<(), ServerStoreError>> + Send;

    fn connections(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<ServerConnection>, ServerStoreError>> + Send;

    fn connection(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> impl Future<Output = Result<Option<ServerConnection>, ServerStoreError>> + Send;

    fn disconnect(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn pin_host_key(
        &self,
        server: &ServerId,
        host_key: &str,
    ) -> impl Future<Output = Result<(), ServerStoreError>> + Send;

    fn swap_key(
        &self,
        team: &TeamId,
        server: &ServerId,
        from: Option<&str>,
        to: Option<ConnectionKey>,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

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
        team: &TeamId,
        now: Timestamp,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn label(
        &self,
        team: &TeamId,
        server: &ServerId,
        labels: BTreeSet<ServerLabel>,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn placements(&self) -> impl Future<Output = Result<Vec<Placement>, ServerStoreError>> + Send;

    fn retired(&self, server: &ServerId) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;
}
