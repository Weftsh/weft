use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{ServerApps, ServerId, TeamId, Timestamp};
use weft_ports::{AppStateStore, AppStateStoreError};

use crate::lock;

/// Each server's last word on its apps, with its team.
#[derive(Debug, Default)]
pub struct MemoryAppStates {
    servers: Mutex<BTreeMap<ServerId, (TeamId, ServerApps)>>,
}

impl AppStateStore for MemoryAppStates {
    async fn record(&self, team: &TeamId, said: ServerApps) -> Result<(), AppStateStoreError> {
        let mut servers = lock(&self.servers);
        if servers.get(&said.server).is_some_and(|(_, kept)| kept.at > said.at) {
            return Ok(());
        }
        let mut said = said;
        said.apps.sort_by(|a, b| (&a.project, &a.revision).cmp(&(&b.project, &b.revision)));
        said.apps.dedup_by(|a, b| (&a.project, &a.revision) == (&b.project, &b.revision));
        servers.insert(said.server.clone(), (team.clone(), said));
        Ok(())
    }

    async fn read(&self, team: &TeamId, since: Timestamp) -> Result<Vec<ServerApps>, AppStateStoreError> {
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

    weft_testkit::app_state_store_contract!((MemoryAppStates::default(), ()));
}
