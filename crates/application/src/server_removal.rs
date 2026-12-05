//! Removing a server Weft did not make in a cloud (decision 0063): one connected over SSH and installed over SSH or
//! by its script. Refused while an app is placed on it, as destroying one Weft made is; otherwise drained and
//! retired through the autoscaler's compare-and-sets (`retire_empty`), or buried when its agent never called in, so
//! its key reaches nothing from then on. Then Weft takes itself off the server over SSH, with the key it made for
//! it, and forgets that key whatever the server answered: once a server is removed, Weft holds no way into it.

use std::time::Duration;

use weft_domain::{ServerConnection, ServerId, ServerRecord, Standing, TeamId, Timestamp};
use weft_ports::{Credential, Remote, RemoteShell, Sealer, ServerStore, ServerStoreError};

use crate::connect::ssh_key_context;

/// What takes Weft off a server, as root: the script every install leaves there (`install.rs`).
pub const UNINSTALL_COMMAND: &str = "if [ \"$(id -u)\" = 0 ]; then /usr/local/bin/weft-uninstall; \
else sudo -n /usr/local/bin/weft-uninstall; fi 2>&1";

/// What a person runs on the server when Weft could not.
pub const UNINSTALL_BY_HAND: &str = "sudo weft-uninstall";

const UNINSTALL_LIMIT: Duration = Duration::from_secs(120);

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
        "{server} runs {apps} app(s), and Weft cannot move apps between servers yet: it is kept. Remove the \
         projects it runs first, or keep it"
    )]
    RunsApps { server: String, apps: usize },
    #[error(transparent)]
    Servers(#[from] ServerStoreError),
}

/// How a removal left the server itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TakenOff {
    /// Weft took itself off over SSH: its agent, router, apps and all they kept.
    Done,
    /// Weft could not, and why: what it left there is taken off by `UNINSTALL_BY_HAND`.
    Not(String),
    /// Weft was never installed there: its agent never called in.
    NeverInstalled,
}

/// Why `retire_empty` kept a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kept {
    RunsApps(usize),
    Store(ServerStoreError),
}

impl From<ServerStoreError> for Kept {
    fn from(error: ServerStoreError) -> Self {
        Self::Store(error)
    }
}

/// Drains `record`'s server, then retires it, through the autoscaler's compare-and-sets
/// (`specs/tla/Autoscaler.tla`): while an app is placed on it, it is put back as it stood and kept, so no app is
/// ever left on a server that is gone. A server already retired stays so.
pub(crate) async fn retire_empty<S: ServerStore>(store: &S, record: &ServerRecord) -> Result<(), Kept> {
    if record.standing == Standing::Retired {
        return Ok(());
    }
    let id = &record.id;
    let drained = record.standing == Standing::Draining
        || store.stand(id, Standing::Active, Standing::Draining, false).await?;
    if drained && store.retire(id).await? {
        return Ok(());
    }
    if record.standing == Standing::Active {
        store.stand(id, Standing::Draining, Standing::Active, false).await?;
    }
    Err(Kept::RunsApps(store.placements().await?.iter().filter(|p| p.server == *id).count()))
}

#[derive(Debug)]
pub struct Removal<'a, S, X: ?Sized, R: ?Sized> {
    pub store: &'a S,
    pub sealer: &'a X,
    pub shell: &'a R,
}

impl<S: ServerStore, X: Sealer + ?Sized, R: RemoteShell + ?Sized> Removal<'_, S, X, R> {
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
            retire_empty(self.store, record).await.map_err(|kept| match kept {
                Kept::RunsApps(apps) => RemoveError::RunsApps { server: id.to_owned(), apps },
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

    /// Runs `weft-uninstall` on the server over SSH, as root, held to the host key it first presented.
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
            Ok(ran) if ran.status == Some(0) => TakenOff::Done,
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
