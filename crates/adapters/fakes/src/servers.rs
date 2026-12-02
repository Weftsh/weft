use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{EnvTarget, Placement, ProjectId, ServerConnection, ServerId, ServerRecord, Timestamp};
use weft_ports::{ServerStore, ServerStoreError};

use crate::lock;

#[derive(Debug, Default)]
pub struct MemoryServers(
    Mutex<BTreeMap<ServerId, ServerRecord>>,
    Mutex<BTreeMap<ServerId, ServerConnection>>,
    Mutex<BTreeMap<(ProjectId, &'static str), Placement>>,
);

/// A placement's key, in the order `placements` lists them: by project, then environment by name.
fn key(placement: &Placement) -> (ProjectId, &'static str) {
    (placement.project.clone(), EnvTarget::as_str(placement.environment))
}

impl ServerStore for MemoryServers {
    async fn seen(
        &self,
        server: &ServerId,
        agent_version: &str,
        memory_mb: Option<u64>,
        now: Timestamp,
    ) -> Result<(), ServerStoreError> {
        let mut servers = lock(&self.0);
        let record = servers.entry(server.clone()).or_insert_with(|| ServerRecord {
            id: server.clone(),
            agent_version: agent_version.to_owned(),
            first_seen: now,
            last_seen: now,
            memory_mb,
        });
        record.agent_version = agent_version.to_owned();
        record.last_seen = now;
        record.memory_mb = memory_mb;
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

    async fn place(&self, placement: Placement) -> Result<Placement, ServerStoreError> {
        Ok(lock(&self.2).entry(key(&placement)).or_insert(placement).clone())
    }

    async fn placements(&self) -> Result<Vec<Placement>, ServerStoreError> {
        Ok(lock(&self.2).values().cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::server_store_contract!((MemoryServers::default(), ()));
}
