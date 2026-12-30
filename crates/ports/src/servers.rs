//! Where the control plane keeps what each server's agent last told it.

use std::future::Future;

use std::collections::BTreeSet;

use weft_domain::marketplace::MarketplaceName;
use weft_domain::{
    AgentReport, ConnectionKey, NeedsPlan, Placement, ProjectId, ServerCap, ServerConnection, ServerId,
    ServerLabel, ServerRecord, Standing, TeamId, Timestamp,
};

use crate::FigureStore;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ServerStoreError {
    #[error("the server registry is unavailable: {0}")]
    Unavailable(String),
}

/// What an agent's call for a server came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heartbeat {
    /// Its server had no record: this call made it.
    First,
    /// Its server has called before, or was buried before it ever did.
    Again,
    /// The server is another team's: nothing was written.
    AnotherTeams,
}

/// What the caller of `swap_key` saw a connection hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySeen<'a> {
    /// The key with this public half.
    Key(&'a str),
    /// No key, and an install stamp taken after that was seen: every install made before has an older one, whether or
    /// not its agent has called yet.
    NoKey { stamp: u64 },
}

/// Servers, by id, each a team's (decision 0041).
///
/// - `called` records an agent's call for a server of `team`: a new server is added as that team's, a known
///   one of that team gets its version, memory, address and last contact updated (its first contact is kept). A known
///   server of another team is left as it is, and `called` says so: an agent never takes over another
///   team's server. Of calls made at once one alone is the server's first (`specs/tla/FirstCall.tla`). `seen` is the same
///   and says only whether the server is the team's. While its agent says the team's bucket does not answer it, the store keeps the time of the first
///   call that said so, with the last call's reason; a call that does not say so forgets it (decision 0169).
/// - `list` returns a team's servers, sorted by id. `fleet` returns every team's servers that called in at
///   `since` or later and are not retired, sorted by id: what an agent rollout counts (decision 0069), and only the
///   operator's.
/// - `list_of` returns what `list` returns for each of many teams, by team, then by id: retired and buried servers
///   too, a team named twice once, and no other team's. It is for a pass over every team: whoever works for one team
///   asks for that team's `list`.
/// - `connect` keeps a server connected over SSH but not installed yet (decision 0016), as its team's. With a `cap` it
///   is a compare-and-set (`specs/tla/Allowance.tla`'s count and insert in one step): kept only while the team holds
///   fewer servers than that, called in and not retired, connected, or reserved in its cloud accounts, each counted
///   once, so servers added at once never pass it together; else it says why not.
///   `connections` lists a team's by id, and `connection` finds one of a team's; `disconnect` forgets one of a
///   team's, the key Weft made for it with it, and says whether there was one.
///   `connection_ids_of` returns whose each connection of many teams is and its server's id, by team, then by id, a team
///   named twice once, and no other team's. It is for counting them: one whose key or address does not read back is there.
/// - `pin_host_key` keeps the key the server presented on its first SSH connection, which every later
///   connection is held to. Pinning a server that was never connected does nothing.
/// - `swap_key` replaces the SSH key one of a team's connections holds with `to` (or none), only if it still
///   holds what the caller saw (`from`), and says whether it did: a compare-and-set, so of two rotations, or a rotation
///   and a revocation, one wins (`specs/tla/SshKey.tla`). A key stored where none was held counts, in the same step, as
///   not kept and from the caller's stamp on; one that replaces another changes neither (decision 0251).
/// - `place` is a compare-and-set (`specs/tla/Placement.tla`): it records the placement only if the app (its
///   project and environment) has none, its server stands active (one never seen counts as active) and has room for
///   `memory_mb` beside what is placed on it, the moves booked onto it hold and is spread on it (room for anything while
///   its agent has not said its memory), all judged in one step, and returns the placement the app has afterwards,
///   whichever won, or `None` if it has none. `place_regardless` does the same but for the room, for an app that
///   nothing but that server can run. Nothing is placed for a project that was deleted (`specs/tla/GoneProject.tla`),
///   nor is a move of it booked (`MoveStore`) or a spread of it started (`SpreadStore`), whoever read it before.
///   `placements` lists them all, by project, then environment by name, `placements_of` those of them that are
///   of one of `projects`, and `placements_in` those on a server of `team` (`team_of`), whatever their project.
/// - `stand` and `retire` are compare-and-sets (`specs/tla/Autoscaler.tla`, `specs/tla/WhoDrains.tla`): `stand` moves a
///   server from one standing to another only if it stands as `from`; `retire` moves a draining server on which no app
///   is placed or spread, that no move in flight leaves or takes (`MoveStore`), and that no marketplace service is on
///   (`specs/tla/ServiceRuns.tla`), to retired, all judged in one step. Each says whether it did.
///   A `stand` to draining records who drains the server, the autoscaler with `autoscaler` and a person without
///   (`MoveStore::drained_by`), also of one that drains already, whose drain a person takes over so; one to active
///   forgets it. For the autoscaler, `stand` drains only a server beside which another of its team stays active, that no
///   app is leaving for memory and that no marketplace service is on, and makes none active again that a person drains. A
///   `stand` from active to draining ends the server's spreads in the same step (`SpreadStore`): a starting one at once, a
///   serving one by leaving. An agent's call (`seen`) never changes a server's standing.
/// - `bury` gives up on a server whose agent never called in (`specs/tla/ServerLifecycle.tla`): it writes a
///   record for it, retired and its team's, only if there is none, and says whether it did. An agent that calls in first keeps
///   its server; one that calls in after finds it retired, and nothing is placed on it.
/// - `label` sets what one of a team's servers takes (a new server takes everything), and says whether the
///   team had such a server; an agent's call never changes its labels either.
/// - `send_lines` switches whether Weft's own lines may be taken from one of a team's servers, and says whether the team
///   has such a server that is not retired; for any other it writes nothing. It is where the consent to send something
///   off a customer's server is kept: every server is off until this switches it on, and nothing else ever does, an
///   agent's call neither. `sending_lines` answers which of a team's servers are on. A retired server is never among
///   them, whatever was written before.
/// - `retired` says whether a server is retired (removed, destroyed or buried): its key reaches nothing from then
///   on. A server with no record is not.
/// - `team_of` says whose a server is: the team whose agent first called for it or that buried it, retired or not,
///   and `None` for one with no record. It reads that server's record alone.
/// - `services_on` names the marketplace services that are on one of a team's servers, by name. One that was deleted is not
///   among them, though its server has yet to remove it (`GoneServices`).
/// - How much memory a placed app has set aside changes as a deploy is handed out, in the same store: `FigureStore`.
/// - What a server's team was last told of it changes with the word that tells it: `TellsOfServers`.
pub trait ServerStore: FigureStore {
    fn called(
        &self,
        server: &ServerId,
        team: &TeamId,
        report: &AgentReport,
        now: Timestamp,
    ) -> impl Future<Output = Result<Heartbeat, ServerStoreError>> + Send;

    fn seen(
        &self,
        server: &ServerId,
        team: &TeamId,
        report: &AgentReport,
        now: Timestamp,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send {
        async move { Ok(self.called(server, team, report, now).await? != Heartbeat::AnotherTeams) }
    }

    fn list(&self, team: &TeamId)
    -> impl Future<Output = Result<Vec<ServerRecord>, ServerStoreError>> + Send;

    /// This reads each team's `list`; a store that can answer in one read does so instead.
    fn list_of(
        &self,
        teams: &[TeamId],
    ) -> impl Future<Output = Result<Vec<ServerRecord>, ServerStoreError>> + Send {
        async move {
            let mut all = Vec::new();
            for team in teams.iter().collect::<BTreeSet<_>>() {
                all.extend(self.list(team).await?);
            }
            Ok(all)
        }
    }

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

    /// This reads each team's `connections`; a store that can answer in one read, of no key and no address, does so
    /// instead.
    fn connection_ids_of(
        &self,
        teams: &[TeamId],
    ) -> impl Future<Output = Result<Vec<(TeamId, ServerId)>, ServerStoreError>> + Send {
        async move {
            let mut all = Vec::new();
            for team in teams.iter().collect::<BTreeSet<_>>() {
                all.extend(self.connections(team).await?.into_iter().map(|one| (one.team, one.id)));
            }
            Ok(all)
        }
    }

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
        from: KeySeen<'_>,
        to: Option<ConnectionKey>,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn place(
        &self,
        placement: Placement,
    ) -> impl Future<Output = Result<Option<Placement>, ServerStoreError>> + Send;

    fn place_regardless(
        &self,
        placement: Placement,
    ) -> impl Future<Output = Result<Option<Placement>, ServerStoreError>> + Send;

    fn stand(
        &self,
        server: &ServerId,
        from: Standing,
        to: Standing,
        autoscaler: bool,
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

    fn send_lines(
        &self,
        team: &TeamId,
        server: &ServerId,
        on: bool,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn sending_lines(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<BTreeSet<ServerId>, ServerStoreError>> + Send;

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

    /// The placements on `team`'s servers, retired ones too, as `MoveStore::moving_in` answers its moves: for what is
    /// done about one server, whose team is at hand and whose apps are not. This reads `placements`; a store that can
    /// read only those does so instead.
    fn placements_in(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<Placement>, ServerStoreError>> + Send {
        async move {
            let mut all = self.placements().await?;
            let servers: BTreeSet<ServerId> = self.list(team).await?.into_iter().map(|s| s.id).collect();
            all.retain(|placement| servers.contains(&placement.server));
            Ok(all)
        }
    }

    fn services_on(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> impl Future<Output = Result<Vec<MarketplaceName>, ServerStoreError>> + Send;

    fn retired(&self, server: &ServerId) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn team_of(
        &self,
        server: &ServerId,
    ) -> impl Future<Output = Result<Option<TeamId>, ServerStoreError>> + Send;
}
