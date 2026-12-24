//! The installs over SSH of each server, and giving its key up by them, in memory (decision 0251).

use std::collections::BTreeMap;

use weft_domain::connect::SshInstall;
use weft_domain::{ServerConnection, ServerId, Timestamp};
use weft_ports::{InstallBegun, ServerStoreError, SshInstallStore};

use crate::{MemoryServers, lock};

/// Each server's installs over SSH, by stamp.
pub(crate) type SshInstalls = BTreeMap<ServerId, BTreeMap<u64, SshInstall>>;

impl MemoryServers {
    /// Whether the connection's key is due. Called with the connections held, before the locks it takes.
    fn due(&self, connection: &ServerConnection, now: Timestamp) -> bool {
        let of = (connection.id.clone(), connection.team.clone());
        let sealed = lock(&self.8).get(&of).map_or(0, |binding| binding.stamps.sealed);
        let installs: Vec<SshInstall> =
            lock(&self.13).get(&connection.id).into_iter().flat_map(BTreeMap::values).copied().collect();
        connection.key_due(&installs, sealed, now)
    }
}

impl SshInstallStore for MemoryServers {
    async fn begin_install(&self, install: InstallBegun<'_>) -> Result<bool, ServerStoreError> {
        let mut connections = lock(&self.1);
        let Some(connection) = connections
            .get_mut(install.server)
            .filter(|c| c.key.as_ref().is_some_and(|key| key.public_key == install.public_key))
        else {
            return Ok(false);
        };
        let mut installs = lock(&self.13);
        let theirs = installs.entry(install.server.clone()).or_default();
        if theirs.contains_key(&install.stamp) {
            return Err(ServerStoreError::Unavailable("two installs of one stamp".to_owned()));
        }
        theirs.retain(|stamp, earlier| *stamp > install.stamp || earlier.worked.is_none());
        let begun = SshInstall { stamp: install.stamp, began_at: install.at, worked: None };
        theirs.insert(install.stamp, begun);
        connection.keep_key |= install.keep_key;
        Ok(true)
    }

    async fn end_install(&self, server: &ServerId, stamp: u64, worked: bool) -> Result<(), ServerStoreError> {
        if let Some(install) = lock(&self.13).get_mut(server).and_then(|theirs| theirs.get_mut(&stamp)) {
            install.worked.get_or_insert(worked);
        }
        Ok(())
    }

    async fn keys_due(&self, now: Timestamp) -> Result<Vec<ServerId>, ServerStoreError> {
        let connections = lock(&self.1);
        Ok(connections.values().filter(|c| self.due(c, now)).map(|c| c.id.clone()).collect())
    }

    async fn give_up_key(
        &self,
        server: &ServerId,
        now: Timestamp,
    ) -> Result<Option<ServerConnection>, ServerStoreError> {
        let mut connections = lock(&self.1);
        let Some(connection) = connections.get_mut(server).filter(|c| self.due(c, now)) else {
            return Ok(None);
        };
        let held = connection.clone();
        connection.key = None;
        Ok(Some(held))
    }
}
