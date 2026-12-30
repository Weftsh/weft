//! Which of a team's servers a new service goes to, or why none can take it (decision 0214). A service holds its memory as
//! an app does, so the room is what an app is placed by (`Placing::where_to`): what apps, booked moves, spreads and other
//! services leave. What is read here only chooses. The store judges the server again as it writes (`specs/tla/Placement.tla`).

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::slice::from_ref;

use weft_domain::marketplace::{MarketplaceName, MarketplaceService, ServiceTemplate};
use weft_domain::{Connection, ServerId, ServerRecord, Standing, TeamId, Timestamp};
use weft_ports::{
    Clock, EnvStore, Ids, MarketplaceStore, MarketplaceStoreError, MoveStore, ProjectStore, Sealer,
    ServerStore, SpreadStore, StorageStore, Tokens,
};

use super::{Marketplace, MarketplaceError, ShownService, unavailable};
use crate::placing::{Placing, WhereTo};

/// How often the servers are looked at while each one chosen changes before the service is written there.
const LOOKS: usize = 3;

/// How Weft reaches a server to put a newer agent on it. Only `connect` makes a connection, so a server without one is
/// one Weft made in a cloud account (decision 0021).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reached {
    OverSsh,
    /// Not at all: it installed Weft as it first booted.
    MadeInACloud,
}

/// Why a server of the team's cannot run a new service.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, thiserror::Error)]
pub enum CannotRun {
    #[error("was removed")]
    Retired,
    #[error("is draining")]
    Draining,
    #[error("is offline")]
    Offline,
    #[error("runs apps as plain processes, and a service runs only in a container")]
    PlainProcesses,
    #[error("says it runs no services, as an agent of an older release does (its agent is {agent})")]
    // `reached` first: sorted by it, the servers one advice is for stand together.
    OlderAgent { reached: Reached, agent: String },
    #[error("has {free_mb} MB free of the {needs_mb} MB the service needs")]
    NoRoom { free_mb: u64, needs_mb: u64 },
}

impl CannotRun {
    /// What a person can do about it on the server `on`, where anything can be.
    fn to_do(&self, on: &str) -> Option<String> {
        Some(match self {
            Self::Retired => return None,
            Self::Draining => format!("`weft servers undrain {on}` takes it back"),
            Self::Offline => {
                "`systemctl status weft-agent` there says why its agent does not call".to_owned()
            }
            Self::PlainProcesses => {
                "`journalctl -u weft-agent` there says why its agent runs no containers".to_owned()
            }
            // Weft gives its key up once an agent has called in (decision 0251), and installs nothing without one.
            Self::OlderAgent { reached: Reached::OverSsh, .. } => format!(
                "`weft servers rotate-key {on}` makes an SSH key to add there if Weft holds none, then `weft servers \
                 install {on}` puts the newest agent there, and if it still runs no services, `journalctl -u \
                 weft-agent` there says why"
            ),
            Self::OlderAgent { reached: Reached::MadeInACloud, .. } => format!(
                "`weft servers create <provider>` makes a new server with the newest agent, then `weft servers drain \
                 {on}` and `weft servers destroy {on}` remove the old one"
            ),
            Self::NoRoom { .. } => {
                "remove an app from it or give one less memory, or delete a service on it (`weft marketplace \
                 delete <name>`)"
                    .to_owned()
            }
        })
    }
}

/// The words for the server that was named.
pub(super) fn not_on(server: &ServerId, why: &CannotRun) -> String {
    let to_do = why.to_do(server.as_str()).map(|to_do| format!("{to_do}. Or ")).unwrap_or_default();
    format!("{server} {why}: {to_do}name another server, or none for the one with the most room")
}

/// The words where none was named: every server's reason, and each advice once, after the servers it is for.
pub(super) fn none_takes(stopped: &[(ServerId, CannotRun)]) -> String {
    let alike = stopped.chunk_by(|(_, one), (_, next)| one.to_do("") == next.to_do(""));
    let said = alike.filter_map(|servers| {
        let (first, why) = servers.first()?;
        let on = if servers.len() == 1 { first.as_str() } else { "<server>" };
        let each: Vec<String> = servers.iter().map(|(server, why)| format!("{server} {why}")).collect();
        let to_do = why.to_do(on).map(|to_do| format!(": {to_do}")).unwrap_or_default();
        Some(format!("{}{to_do}", each.join(", ")))
    });
    format!(
        "no server of the team's can take it. {}. Or connect another with `weft servers connect <host>`",
        said.collect::<Vec<_>>().join("; ")
    )
}

/// The megabytes free on `server`, which can run a service that needs `needs_mb`, or why it cannot. `over_ssh` are the
/// team's servers that are connected over SSH.
fn free_on(
    there: &WhereTo,
    over_ssh: &BTreeSet<ServerId>,
    server: &ServerRecord,
    needs_mb: u64,
    now: Timestamp,
) -> Result<u64, CannotRun> {
    match server.standing {
        Standing::Active => {}
        Standing::Draining => return Err(CannotRun::Draining),
        Standing::Retired => return Err(CannotRun::Retired),
    }
    if server.connection(now) == Connection::Offline {
        return Err(CannotRun::Offline);
    }
    if !server.runs_services {
        return Err(if server.plain_processes {
            CannotRun::PlainProcesses
        } else {
            let reached =
                if over_ssh.contains(&server.id) { Reached::OverSsh } else { Reached::MadeInACloud };
            CannotRun::OlderAgent { reached, agent: server.agent_version.clone() }
        });
    }
    let free_mb = there.room.iter().find(|room| room.id == server.id).map_or(0, |room| room.free_mb());
    if free_mb < needs_mb { Err(CannotRun::NoRoom { free_mb, needs_mb }) } else { Ok(free_mb) }
}

/// The server a service that needs `needs_mb` goes to: the one `named`, or the one with the most free memory, and of two
/// alike the lowest id, as an app does.
fn chosen(
    there: &WhereTo,
    over_ssh: &BTreeSet<ServerId>,
    named: Option<&str>,
    needs_mb: u64,
    now: Timestamp,
) -> Result<ServerId, MarketplaceError> {
    if let Some(named) = named {
        let server = there.records.iter().find(|server| server.id.as_str() == named);
        let server = server.ok_or_else(|| MarketplaceError::NoServer(named.to_owned()))?;
        let refused = |why| MarketplaceError::CannotRunOn { server: server.id.clone(), why };
        return free_on(there, over_ssh, server, needs_mb, now).map(|_| server.id.clone()).map_err(refused);
    }
    let (mut stopped, mut takes) = (Vec::new(), Vec::new());
    // One that was removed is no server of the team's any more to whoever named none.
    for server in there.records.iter().filter(|server| server.standing != Standing::Retired) {
        match free_on(there, over_ssh, server, needs_mb, now) {
            Ok(free_mb) => takes.push((free_mb, Reverse(&server.id))),
            Err(why) => stopped.push((server.id.clone(), why)),
        }
    }
    if let Some((_, Reverse(most))) = takes.into_iter().max() {
        return Ok(most.clone());
    }
    if stopped.is_empty() {
        return Err(MarketplaceError::NoServerYet);
    }
    stopped.sort_by(|(one, why), (other, because)| (why, one).cmp(&(because, other)));
    Err(MarketplaceError::NoneCanRunIt(stopped))
}

impl<M, P, E, S, B, X, C, I, T> Marketplace<'_, M, P, E, S, B, X, C, I, T>
where
    M: MarketplaceStore,
    P: ProjectStore,
    E: EnvStore,
    S: ServerStore + MoveStore + SpreadStore,
    B: StorageStore,
    X: Sealer + ?Sized,
    C: Clock + ?Sized,
    I: Ids + ?Sized,
    T: Tokens + ?Sized,
{
    /// Puts a service of `entry`, whatever its status in the catalog, on a server that can run it. One left empty is none
    /// named. A server that changed between the look and the write is looked at again, so that the refusal is of how it is.
    pub(super) async fn provision_entry(
        &self,
        team: &TeamId,
        entry: &ServiceTemplate,
        name: MarketplaceName,
        server: Option<&str>,
    ) -> Result<ShownService, MarketplaceError> {
        let named = server.map(str::trim).filter(|server| !server.is_empty());
        let new = self.begun(team, entry, name)?;
        let placing = Placing { servers: self.servers, clock: self.clock };
        for _ in 0..LOOKS {
            let projects = self.projects.list(team).await.map_err(unavailable)?;
            // Before the servers: a removal takes the connection away last, so none here is mistaken for one Weft made.
            let connected = self.servers.connection_ids_of(from_ref(team)).await.map_err(unavailable)?;
            let over_ssh = connected.into_iter().map(|(_, id)| id).collect();
            let there = placing.where_to(team, &projects).await.map_err(unavailable)?;
            let on = chosen(&there, &over_ssh, named, new.memory_mb.unwrap_or_default(), self.clock.now())?;
            let service = MarketplaceService { server: Some(on), ..new.clone() };
            match self.services.create(service.clone()).await {
                Ok(()) => return self.shown(team, service).await,
                Err(
                    MarketplaceStoreError::NoServer
                    | MarketplaceStoreError::ServerStands(_)
                    | MarketplaceStoreError::RunsNoServices
                    | MarketplaceStoreError::NoRoom,
                ) => {}
                Err(other) => return Err(other.into()),
            }
        }
        Err(MarketplaceError::Unavailable("the team's servers keep changing: try again".to_owned()))
    }
}
