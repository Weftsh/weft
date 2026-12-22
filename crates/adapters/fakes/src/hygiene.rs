use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{ServerHygiene, ServerId, TeamId, Timestamp};
use weft_ports::{HygieneStore, HygieneStoreError};

use crate::lock;

/// Each server's last Server Hygiene & Patch Status report, with its team.
#[derive(Debug, Default)]
pub struct MemoryHygiene {
    servers: Mutex<BTreeMap<ServerId, (TeamId, ServerHygiene)>>,
}

impl HygieneStore for MemoryHygiene {
    async fn record(&self, team: &TeamId, said: ServerHygiene) -> Result<(), HygieneStoreError> {
        let mut servers = lock(&self.servers);
        if servers.get(&said.server).is_some_and(|(of, kept)| of != team || kept.at > said.at) {
            return Ok(());
        }
        servers.insert(said.server.clone(), (team.clone(), said));
        Ok(())
    }

    async fn read(&self, team: &TeamId, since: Timestamp) -> Result<Vec<ServerHygiene>, HygieneStoreError> {
        let servers = lock(&self.servers);
        Ok(servers
            .values()
            .filter(|(of, said)| of == team && said.at >= since)
            .map(|(_, said)| said.clone())
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::hygiene_store_contract!((MemoryHygiene::default(), ()));
}
