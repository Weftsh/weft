//! Removing a server Weft did not make in a cloud (decision 0063): one connected over SSH and installed over SSH or
//! by its script. Refused while an app is placed on it, as destroying one Weft made is; otherwise drained and
//! retired in one step of the store's (`retire_empty`), or buried when its agent never called in, so
//! its key reaches nothing from then on. Then Weft takes itself off the server over SSH, with the key it made for
//! it, takes that key's line out of `authorized_keys` (decision 0070's one-key edit), and forgets the key whatever
//! the server answered: once a server is removed, Weft holds no way into it and leaves nothing of its own there.

use std::time::Duration;

use weft_domain::{ServerConnection, ServerId, ServerRecord, Standing, TeamId, Timestamp};
use weft_ports::{
    Credential, KeyEdit, MoveStore, Remote, RemoteShell, Sealer, ServerStore, ServerStoreError, SpreadStore,
};

use crate::connect::ssh_key_context;

/// What takes Weft off a server, as root: the script every install leaves there (`install.rs`).
pub const UNINSTALL_COMMAND: &str = "if [ \"$(id -u)\" = 0 ]; then /usr/local/bin/weft-uninstall; \
else sudo -n /usr/local/bin/weft-uninstall; fi 2>&1";

/// What a person runs on the server when Weft could not.
pub const UNINSTALL_BY_HAND: &str = "sudo weft-uninstall";

const UNINSTALL_LIMIT: Duration = Duration::from_secs(120);
const KEY_LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoveError {
    #[error("no server {0} in this team")]
    NotFound(String),
    #[error("{0} was removed already")]
    AlreadyRemoved(String),
    #[error(
        "Weft made {server} in {cloud}: `weft servers destroy {server}` removes it and deletes the machine"
    )]
    MadeInCloud { server: String, cloud: String },
    #[error(transparent)]
    RunsApps(StillRuns),
    #[error(transparent)]
    Servers(#[from] ServerStoreError),
}

/// How a removal left the server itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TakenOff {
    /// Weft took itself off over SSH: its agent, router, apps and all they kept, and its key's line.
    Done,
    /// Weft took itself off, but could not take its key's `line` out of `authorized_keys`, and why. Weft forgets
    /// the key all the same, so the line opens nothing; the owner takes it out by hand.
    KeyLeft { line: String, why: String },
    /// Weft could not, and why: what it left there is taken off by `UNINSTALL_BY_HAND`.
    Not(String),
    /// Weft was never installed there: its agent never called in.
    NeverInstalled,
}

/// What keeps a server: how many apps run there, arrive there or are still forwarded for there, and whether it drains
/// already.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{server} still runs {apps} app(s){}", what_then(.server, *.draining))]
pub struct StillRuns {
    pub server: ServerId,
    pub apps: usize,
    pub draining: bool,
}

fn what_then(server: &ServerId, draining: bool) -> String {
    match draining {
        true => ", which are leaving it: try again once they have".to_owned(),
        false => format!(
            ": drain it first with `weft servers drain {server}`, which moves them to the team's other servers"
        ),
    }
}

/// Why `retire_empty` kept a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kept {
    RunsApps(StillRuns),
    Store(ServerStoreError),
}

impl From<ServerStoreError> for Kept {
    fn from(error: ServerStoreError) -> Self {
        Self::Store(error)
    }
}

/// Drains `record`'s server and retires it in one step (`ServerStore::drain_and_retire`, the compare-and-sets of
/// `specs/tla/Autoscaler.tla`), unless an app runs there: placed there, spread to it, on its way there, or moved off it
/// and still forwarded for (decision 0071). Then the server is kept as it stood, serving what it served, so no app is
/// ever left on a server that is gone. A server already retired stays so.
pub(crate) async fn retire_empty<S: ServerStore + MoveStore + SpreadStore>(
    store: &S,
    record: &ServerRecord,
) -> Result<(), Kept> {
    let id = &record.id;
    // ast-grep-ignore: pool-changed-untold (a person asked for it by the API, whose own log says who)
    if record.standing == Standing::Retired || store.drain_and_retire(id).await? {
        return Ok(());
    }
    let spreads = store.spreads().await?;
    let spread = spreads.iter().filter(|s| s.server == *id && s.phase.runs()).count();
    let placed = store.placements().await?.iter().filter(|p| p.server == *id).count();
    let moving = store.moving().await?;
    let arriving = moving.iter().filter(|m| m.to == *id && m.phase.holds_room()).count();
    let forwarded = moving.iter().filter(|m| m.from == *id && !m.phase.holds_room() && m.phase.in_flight());
    let apps = placed + spread + arriving + forwarded.count();
    Err(Kept::RunsApps(StillRuns {
        server: id.clone(),
        apps,
        draining: record.standing == Standing::Draining,
    }))
}

#[derive(Debug)]
pub struct Removal<'a, S, X: ?Sized, R: ?Sized> {
    pub store: &'a S,
    pub sealer: &'a X,
    pub shell: &'a R,
}

impl<S: ServerStore + MoveStore + SpreadStore, X: Sealer + ?Sized, R: RemoteShell + ?Sized>
    Removal<'_, S, X, R>
{
    /// Removes `id`, one of `team`'s servers not made in a cloud (the caller asks the cloud accounts first), and
    /// says how it left the server.
    pub async fn remove(&self, team: &TeamId, id: &str, now: Timestamp) -> Result<TakenOff, RemoveError> {
        let not_found = || RemoveError::NotFound(id.to_owned());
        let server = ServerId::parse(id).map_err(|_| not_found())?;
        let connection = self.store.connection(team, &server).await?;
        let mut record = self.record(team, &server).await?;
        if record.is_none() {
            if connection.is_none() {
                return Err(not_found());
            }
            // Its agent never called in: buried, so one that calls in later finds it retired. One that called in
            // just now has a record to retire instead.
            // ast-grep-ignore: pool-changed-untold (as in `retire_empty`)
            if !self.store.bury(&server, team, now).await? {
                record = self.record(team, &server).await?;
            }
        }
        if connection.is_none() && record.as_ref().is_some_and(|r| r.standing == Standing::Retired) {
            return Err(RemoveError::AlreadyRemoved(id.to_owned()));
        }
        if let Some(record) = &record {
            retire_empty(self.store, record).await.map_err(|kept| match kept {
                Kept::RunsApps(still) => RemoveError::RunsApps(still),
                Kept::Store(error) => RemoveError::Servers(error),
            })?;
        }
        let taken_off = match (&connection, &record) {
            (_, None) => TakenOff::NeverInstalled,
            (None, Some(_)) => TakenOff::Not("Weft holds no SSH key for it".to_owned()),
            (Some(connection), Some(_)) => self.take_off(&server, connection).await,
        };
        if connection.is_some() {
            self.store.disconnect(team, &server).await?;
        }
        Ok(taken_off)
    }

    async fn record(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> Result<Option<ServerRecord>, ServerStoreError> {
        Ok(self.store.list(team).await?.into_iter().find(|r| r.id == *server))
    }

    /// Runs `weft-uninstall` on the server over SSH, as root, held to the host key it first presented, then takes
    /// Weft's key out of the SSH user's `authorized_keys`.
    async fn take_off(&self, server: &ServerId, connection: &ServerConnection) -> TakenOff {
        let Some(key) = &connection.key else {
            return TakenOff::Not("Weft holds no SSH key for it since it was revoked".to_owned());
        };
        let Ok(private) = self.sealer.open(&key.sealed_key, &ssh_key_context(server)) else {
            return TakenOff::Not(
                "its SSH key does not open: it was sealed under another WEFT_SECRET_KEY".to_owned(),
            );
        };
        let remote = Remote {
            target: &connection.target,
            credential: Credential::Key(&private),
            host_key: connection.host_key.as_deref(),
        };
        match self.shell.run(&remote, UNINSTALL_COMMAND, b"", UNINSTALL_LIMIT).await {
            // Signing in with the key one last time, before Weft forgets it.
            Ok(ran) if ran.status == Some(0) => {
                match self.shell.edit_keys(&remote, KeyEdit::Drop(&key.public_key), KEY_LIMIT).await {
                    Ok(_) => TakenOff::Done,
                    Err(why) => TakenOff::KeyLeft { line: key.public_key.clone(), why: why.to_string() },
                }
            }
            Ok(ran) => {
                let said = String::from_utf8_lossy(&ran.stdout);
                let last = said.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("nothing");
                let status = ran.status.map_or_else(|| "none".to_owned(), |s| s.to_string());
                TakenOff::Not(format!(
                    "weft-uninstall stopped (exit status {status}), saying {:?}",
                    last.trim()
                ))
            }
            Err(error) => TakenOff::Not(error.to_string()),
        }
    }
}

#[cfg(test)]
#[path = "server_removal_tests.rs"]
mod tests;
