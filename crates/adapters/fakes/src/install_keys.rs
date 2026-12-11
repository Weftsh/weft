//! How far each server's install keys have gone, in memory (decision 0180).

use weft_domain::{ServerId, TeamId};
use weft_ports::{InstallAdmission, InstallKeyStore, ServerStore, ServerStoreError};

use crate::{MemoryServers, lock};

impl InstallKeyStore for MemoryServers {
    async fn admit(
        &self,
        server: &ServerId,
        team: &TeamId,
        stamp: u64,
    ) -> Result<InstallAdmission, ServerStoreError> {
        if self.retired(server).await? {
            return Ok(InstallAdmission::Retired);
        }
        let mut stamps = lock(&self.8);
        let held = stamps.entry((server.clone(), team.clone())).or_default();
        Ok(match held.accept(stamp) {
            Some(accepted) => {
                *held = accepted;
                InstallAdmission::Accepted
            }
            None => InstallAdmission::Spent,
        })
    }

    async fn own_key_used(&self, server: &ServerId, team: &TeamId) -> Result<bool, ServerStoreError> {
        if let Some(held) = lock(&self.8).get_mut(&(server.clone(), team.clone())) {
            *held = held.own_key_used();
        }
        self.retired(server).await
    }
}
