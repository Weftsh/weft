use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use weft_domain::{ServerApps, ServerId, TeamId, Timestamp};
use weft_ports::{AppStateStore, AppStateStoreError};

use crate::lock;

/// Each server's last word on its apps, with its team.
#[derive(Debug, Default)]
pub struct MemoryAppStates {
    servers: Mutex<BTreeMap<ServerId, (TeamId, ServerApps)>>,
    /// Whether they cannot be read (`fail`).
    unread: AtomicBool,
}

impl AppStateStore for MemoryAppStates {
    async fn record(&self, team: &TeamId, said: ServerApps) -> Result<(), AppStateStoreError> {
        let mut servers = lock(&self.servers);
        if servers.get(&said.server).is_some_and(|(of, kept)| of != team || kept.at > said.at) {
            return Ok(());
        }
        let mut said = said;
        said.apps.sort_by(|a, b| (&a.project, &a.revision).cmp(&(&b.project, &b.revision)));
        said.apps.dedup_by(|a, b| (&a.project, &a.revision) == (&b.project, &b.revision));
        servers.insert(said.server.clone(), (team.clone(), said));
        Ok(())
    }

    async fn read(&self, team: &TeamId, since: Timestamp) -> Result<Vec<ServerApps>, AppStateStoreError> {
        if self.unread.load(Ordering::SeqCst) {
            return Err(AppStateStoreError::Unavailable("the fake app states were told to fail".to_owned()));
        }
        let servers = lock(&self.servers);
        Ok(servers
            .values()
            .filter(|(of, said)| of == team && said.at >= since)
            .map(|(_, said)| said.clone())
            .collect())
    }
}

impl MemoryAppStates {
    /// Makes every later `read` fail (`true`), or work again (`false`).
    pub fn fail(&self, failing: bool) {
        self.unread.store(failing, Ordering::SeqCst);
    }

    /// Forgets what servers said of the project's apps, for deleting it (decision 0193).
    pub fn forget_project(&self, project: &weft_domain::ProjectId) {
        for (_, said) in lock(&self.servers).values_mut() {
            said.apps.retain(|app| &app.project != project);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::app_state_store_contract!((MemoryAppStates::default(), ()));
}
