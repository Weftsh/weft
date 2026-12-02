use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{ServerId, ServerRecord, Timestamp};
use weft_ports::{ServerStore, ServerStoreError};

use crate::lock;

#[derive(Debug, Default)]
pub struct MemoryServers(Mutex<BTreeMap<ServerId, ServerRecord>>);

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
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::server_store_contract!((MemoryServers::default(), ()));
}
