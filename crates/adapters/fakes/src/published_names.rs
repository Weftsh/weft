//! At which addresses Weft's names are published, kept beside the servers in `MemoryServers` (decision 0210).

use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::TeamId;
use weft_ports::{PublishedName, PublishedNameStore, ServerStoreError};

use crate::lock;
use crate::reads::Reads;
use crate::servers::MemoryServers;

/// Each name kept, by itself and its team, and how often any was written.
#[derive(Debug, Default)]
pub(crate) struct Published(Mutex<BTreeMap<(String, TeamId), PublishedName>>, Reads);

impl MemoryServers {
    /// How often names were recorded as published or forgotten, whether or not that changed anything.
    pub fn published_writes(&self) -> usize {
        self.15.1.so_far()
    }
}

impl PublishedNameStore for MemoryServers {
    async fn published_names(&self) -> Result<Vec<PublishedName>, ServerStoreError> {
        Ok(lock(&self.15.0).values().cloned().collect())
    }

    async fn published_names_of(&self, team: &TeamId) -> Result<Vec<PublishedName>, ServerStoreError> {
        Ok(lock(&self.15.0).values().filter(|kept| &kept.team == team).cloned().collect())
    }

    async fn record_published(
        &self,
        kept: &[PublishedName],
        gone: &[(TeamId, String)],
    ) -> Result<(), ServerStoreError> {
        self.15.1.one_more();
        let mut names = lock(&self.15.0);
        for (team, name) in gone {
            names.remove(&(name.clone(), team.clone()));
        }
        names.extend(kept.iter().map(|kept| ((kept.name.clone(), kept.team.clone()), kept.clone())));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::published_name_store_contract!((MemoryServers::default(), ()));
}
