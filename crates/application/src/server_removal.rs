//! Removing a server Weft did not make in a cloud (decision 0063): one connected over SSH and installed over SSH or
//! by its script. Refused while an app is placed on it or a marketplace service is on it, as destroying one Weft made is; otherwise drained and
//! retired through the autoscaler's compare-and-sets (`retire_empty`), or buried when its agent never called in, so
//! its key reaches nothing from then on. Then Weft takes itself off the server over SSH, with the key it made for
//! it, takes that key's line out of `authorized_keys` (decision 0070's one-key edit), and forgets the key whatever
//! the server answered: once a server is removed, Weft holds no way into it and leaves nothing of its own there.

use std::fmt;
use std::time::Duration;

use weft_domain::marketplace::MarketplaceName;
use weft_domain::{Connection, ServerConnection, ServerId, ServerRecord, Standing, TeamId, Timestamp};
use weft_ports::{
    Credential, KeyEdit, MoveStore, Remote, RemoteShell, Sealer, ServerStore, ServerStoreError,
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
    #[error(
        "{server} still runs {apps} app(s): drain it first with `weft servers drain {server}`, which moves them to \
         the team's other servers"
    )]
    RunsApps { server: String, apps: usize },
    #[error(transparent)]
    HoldsServices(#[from] HoldsServices),
    #[error(transparent)]
    Servers(#[from] ServerStoreError),
}

/// A server kept for the marketplace services on it, whose data goes with it. Its words say how to take that elsewhere: a
/// backup is made while the server answers, and the delete comes before the restore, as a backup of a service the team
/// still has is restored into no other. The delete also unlinks it, and nothing links it again by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldsServices {
    server: String,
    apps: usize,
    services: Vec<MarketplaceName>,
    offline: bool,
}

impl std::error::Error for HoldsServices {}

impl fmt::Display for HoldsServices {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { server, apps, services, offline } = self;
        if *apps > 0 {
            write!(f, "{}. ", RemoveError::RunsApps { server: server.clone(), apps: *apps })?;
        }
        let names = services.iter().map(MarketplaceName::as_str).collect::<Vec<_>>().join(", ");
        let several = names.rsplit_once(", ").map(|(before, last)| format!("{before} and {last}"));
        let (runs, it, each, its) = match &several {
            Some(runs) => (runs, "<service>", "each", "its"),
            None => (&names, names.as_str(), "it", "the"),
        };
        if *offline {
            let goes = if several.is_some() { each } else { it };
            return write!(
                f,
                "{server} is offline and runs {runs}: if it will not come back, delete {goes} (`weft marketplace \
                 delete {it} --without-backup`), then provision it on another server, restore its last backup there \
                 and link it to its apps again"
            );
        }
        write!(
            f,
            "{server} runs {runs}, and a service does not move to another server: back {each} up (`weft marketplace \
             backup {it}`), delete it once {its} backup is complete (`weft marketplace delete {it}`), then provision \
             it on another server, restore the backup there and link it to its apps again"
        )
    }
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

/// Why `retire_empty` kept a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kept {
    RunsApps(usize),
    HoldsServices(HoldsServices),
    Store(ServerStoreError),
}

impl From<ServerStoreError> for Kept {
    fn from(error: ServerStoreError) -> Self {
        Self::Store(error)
    }
}

/// Drains `record`'s server, then retires it, through the autoscaler's compare-and-sets
/// (`specs/tla/Autoscaler.tla`): while an app is placed on it, or one that moved off it is not done moving (it still
/// forwards to it, decision 0071), or a marketplace service is on it (`specs/tla/ServiceRuns.tla`), it is put back as it
/// stood and kept, so nothing is ever left on a server that is gone. A server already retired stays so. `now` says
/// whether a server that is kept is offline.
pub(crate) async fn retire_empty<S: ServerStore + MoveStore>(
    store: &S,
    record: &ServerRecord,
    now: Timestamp,
) -> Result<(), Kept> {
    if record.standing == Standing::Retired {
        return Ok(());
    }
    drain(store, record, now).await?;
    retire_drained(store, record, now).await
}

/// The first half of `retire_empty`, for a server that something else may keep: drained, and kept as `retire_empty`
/// keeps it while apps or services are on it. `retire_drained` is the other half.
pub(crate) async fn drain_empty<S: ServerStore + MoveStore>(
    store: &S,
    record: &ServerRecord,
    now: Timestamp,
) -> Result<(), Kept> {
    drain(store, record, now).await?;
    match on(store, record, now).await? {
        Kept::RunsApps(0) => Ok(()),
        _ => Err(kept(store, record, now).await?),
    }
}

/// Retires the server of `record`, which says how it stood before it was drained.
pub(crate) async fn retire_drained<S: ServerStore + MoveStore>(
    store: &S,
    record: &ServerRecord,
    now: Timestamp,
) -> Result<(), Kept> {
    if store.retire(&record.id).await? { Ok(()) } else { Err(kept(store, record, now).await?) }
}

/// Refused when somebody else changed how the server stands since `record` was read: theirs to finish, or to undo.
async fn drain<S: ServerStore + MoveStore>(
    store: &S,
    record: &ServerRecord,
    now: Timestamp,
) -> Result<(), Kept> {
    if record.standing == Standing::Draining
        || store.stand(&record.id, Standing::Active, Standing::Draining, false).await?
    {
        return Ok(());
    }
    Err(on(store, record, now).await?)
}

/// Puts the server back as it stood, and says what runs on it.
async fn kept<S: ServerStore + MoveStore>(
    store: &S,
    record: &ServerRecord,
    now: Timestamp,
) -> Result<Kept, ServerStoreError> {
    if record.standing == Standing::Active {
        store.stand(&record.id, Standing::Draining, Standing::Active, false).await?; // conditional-write-dropped: already Active again, or standing moved on; still say what runs
    }
    on(store, record, now).await
}

/// What is on the server.
async fn on<S: ServerStore + MoveStore>(
    store: &S,
    record: &ServerRecord,
    now: Timestamp,
) -> Result<Kept, ServerStoreError> {
    let apps = apps_on(store, record).await?;
    let services = store.services_on(&record.team, &record.id).await?;
    if services.is_empty() {
        return Ok(Kept::RunsApps(apps));
    }
    let offline = record.connection(now) == Connection::Offline;
    Ok(Kept::HoldsServices(HoldsServices { server: record.id.to_string(), apps, services, offline }))
}

async fn apps_on<S: ServerStore + MoveStore>(
    store: &S,
    record: &ServerRecord,
) -> Result<usize, ServerStoreError> {
    let id = &record.id;
    let placed = store.placements_in(&record.team).await?.iter().filter(|p| p.server == *id).count();
    // Moved off it but still forwarded to: placed elsewhere since the switch.
    let moving = store.moving_in(&record.team).await?;
    let forwarding = moving.iter().filter(|m| m.from == *id && !m.phase.holds_room() && m.phase.in_flight());
    Ok(placed + forwarding.count())
}

#[derive(Debug)]
pub struct Removal<'a, S, X: ?Sized, R: ?Sized> {
    pub store: &'a S,
    pub sealer: &'a X,
    pub shell: &'a R,
}

impl<S: ServerStore + MoveStore, X: Sealer + ?Sized, R: RemoteShell + ?Sized> Removal<'_, S, X, R> {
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
            if !self.store.bury(&server, team, now).await? {
                record = self.record(team, &server).await?;
            }
        }
        if connection.is_none() && record.as_ref().is_some_and(|r| r.standing == Standing::Retired) {
            return Err(RemoveError::AlreadyRemoved(id.to_owned()));
        }
        if let Some(record) = &record {
            retire_empty(self.store, record, now).await.map_err(|kept| match kept {
                Kept::RunsApps(apps) => RemoveError::RunsApps { server: id.to_owned(), apps },
                Kept::HoldsServices(holds) => holds.into(),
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
            return TakenOff::Not("Weft holds no SSH key for it".to_owned());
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
pub(crate) mod tests;
