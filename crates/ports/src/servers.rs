//! Where the control plane keeps what each server's agent last told it.

use std::future::Future;

use std::collections::BTreeSet;

use weft_domain::{
    AgentReport, ConnectionKey, NeedsPlan, Placement, ProjectId, ServerCap, ServerConnection, ServerId,
    ServerLabel, ServerRecord, Standing, TeamId, Timestamp,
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
///   team's server. While its agent says the team's bucket does not answer it, the store keeps the time of the first
///   call that said so, with the last call's reason; a call that does not say so forgets it (decision 0169).
/// - `list` returns a team's servers, sorted by id. `fleet` returns every team's servers that called in at
///   `since` or later and are not retired, sorted by id: what an agent rollout counts (decision 0069), and only the
///   operator's.
/// - `connect` keeps a server connected over SSH but not installed yet (decision 0016), as its team's. With a `cap` it
///   is a compare-and-set (`specs/tla/Allowance.tla`'s count and insert in one step): kept only while the team holds
///   fewer servers than that, called in and not retired, connected, or reserved in its cloud accounts, each counted
///   once, so servers added at once never pass it together; else it says why not.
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
///   `placements` lists them all, by project, then environment by name, and `placements_of` those of them that are
///   of one of `projects`.
/// - `stand` and `retire` are the autoscaler's compare-and-sets (`specs/tla/Autoscaler.tla`): `stand` moves a
///   server from one standing to another only if it stands as `from` and, with `keep_one_active`, another
///   server of the same team stays active; `retire` moves a draining server on which no app is placed or spread,
///   and that no move in flight leaves or takes (`MoveStore`), to retired. Each says whether it did. A `stand` from
///   active to draining ends the server's spreads in the same step (`SpreadStore`): a starting one at once, a serving
///   one by leaving. An agent's call (`seen`) never changes a server's standing.
/// - `bury` gives up on a server whose agent never called in (`specs/tla/ServerLifecycle.tla`): it writes a
///   record for it, retired and its team's, only if there is none, and says whether it did. An agent that calls in first keeps
///   its server; one that calls in after finds it retired, and nothing is placed on it.
/// - `label` sets what one of a team's servers takes (a new server takes everything), and says whether the
///   team had such a server; an agent's call never changes its labels either.
/// - `retired` says whether a server is retired (removed, destroyed or buried): its key reaches nothing from then
///   on. A server with no record is not.
/// - `team_of` says whose a server is: the team whose agent first called for it or that buried it, retired or not,
///   and `None` for one with no record. It reads that server's record alone.
/// - `went_offline`, `failed` and `came_back` are compare-and-sets on what a server's team was last told of it
///   (decisions 0074 and 0177, `specs/tla/ServerOffline.tla`), each judged as the store holds the server then, not
///   as the caller read it. `went_offline` keeps the last call as `offline_since` only if the team was told nothing
///   since it was last online, the server is not retired, and its agent last called at `cutoff` or before; it
///   returns that last call. `failed`, asked by a failover whose move took, keeps `last`, the call its failure was
///   judged by, as `offline_since` only if the team was told nothing and the server is not retired, whatever its
///   agent has done since; it returns `last`. `came_back` clears `offline_since` only if it is kept and the agent
///   has called after `cutoff` and after it; it returns what it was. Each returns `None` when it changed nothing,
///   so of control planes looking at once one alone tells the team. An agent's call never changes it.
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
        cap: Option<ServerCap>,
    ) -> impl Future<Output = Result<Result<(), NeedsPlan>, ServerStoreError>> + Send;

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

    /// The placements of a team's projects, for its servers' routing tables (decision 0162). This reads
    /// `placements`; a store that can read only those does so instead.
    fn placements_of(
        &self,
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<Vec<Placement>, ServerStoreError>> + Send {
        async move {
            let mut all = self.placements().await?;
            all.retain(|placement| projects.contains(&placement.project));
            Ok(all)
        }
    }

    fn retired(&self, server: &ServerId) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn team_of(
        &self,
        server: &ServerId,
    ) -> impl Future<Output = Result<Option<TeamId>, ServerStoreError>> + Send;

    fn went_offline(
        &self,
        server: &ServerId,
        cutoff: Timestamp,
    ) -> impl Future<Output = Result<Option<Timestamp>, ServerStoreError>> + Send;

    fn failed(
        &self,
        server: &ServerId,
        last: Timestamp,
    ) -> impl Future<Output = Result<Option<Timestamp>, ServerStoreError>> + Send;

    fn came_back(
        &self,
        server: &ServerId,
        cutoff: Timestamp,
    ) -> impl Future<Output = Result<Option<Timestamp>, ServerStoreError>> + Send;
}
