use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{ServerConnection, ServerId, ServerRecord, Timestamp};
use weft_ports::{ServerStore, ServerStoreError};

use crate::lock;

#[derive(Debug, Default)]
pub struct MemoryServers(
    Mutex<BTreeMap<ServerId, ServerRecord>>,
    Mutex<BTreeMap<ServerId, ServerConnection>>,
);

impl ServerStore for MemoryServers {
    async fn seen(
        &self,
        server: &ServerId,
        agent_version: &str,
        now: Timestamp,
    ) -> Result<(), ServerStoreError> {
        let mut servers = lock(&self.0);
        let record = servers.entry(server.clone()).or_insert_with(|| ServerRecord {
            id: server.clone(),
            agent_version: agent_version.to_owned(),
            first_seen: now,
            last_seen: now,
        });
        record.agent_version = agent_version.to_owned();
        record.last_seen = now;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<ServerRecord>, ServerStoreError> {
        Ok(lock(&self.0).values().cloned().collect())
    }

    async fn connect(&self, connection: ServerConnection) -> Result<(), ServerStoreError> {
        lock(&self.1).insert(connection.id.clone(), connection);
        Ok(())
    }

    async fn connections(&self) -> Result<Vec<ServerConnection>, ServerStoreError> {
        Ok(lock(&self.1).values().cloned().collect())
    }

    async fn connection(&self, server: &ServerId) -> Result<Option<ServerConnection>, ServerStoreError> {
        Ok(lock(&self.1).get(server).cloned())
    }

    async fn pin_host_key(&self, server: &ServerId, host_key: &str) -> Result<(), ServerStoreError> {
        if let Some(connection) = lock(&self.1).get_mut(server) {
            connection.host_key = Some(host_key.to_owned());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::server_store_contract!((MemoryServers::default(), ()));
}
