//! How far each server's install keys have gone, and the call key bound to it, in memory (decisions 0180, 0181).

use weft_domain::call_key::Refused;
use weft_domain::{ServerId, TeamId};
use weft_ports::{InstallAdmission, InstallKeyStore, OwnAdmission, ServerStore, ServerStoreError};

use crate::{MemoryServers, lock};

impl InstallKeyStore for MemoryServers {
    async fn admit(
        &self,
        server: &ServerId,
        team: &TeamId,
        stamp: u64,
        key: &str,
    ) -> Result<InstallAdmission, ServerStoreError> {
        if self.retired(server).await? {
            return Ok(InstallAdmission::Retired);
        }
        let mut held = lock(&self.8);
        let binding = held.entry((server.clone(), team.clone())).or_default();
        Ok(match binding.admit_install(stamp, key) {
            Ok(next) => {
                *binding = next;
                InstallAdmission::Accepted
            }
            Err(Refused::Taken) => InstallAdmission::Taken,
            Err(_) => InstallAdmission::Spent,
        })
    }

    async fn own_key_used(
        &self,
        server: &ServerId,
        team: &TeamId,
        presented: Option<&str>,
    ) -> Result<OwnAdmission, ServerStoreError> {
        if self.retired(server).await? {
            return Ok(OwnAdmission::Retired);
        }
        let mut held = lock(&self.8);
        let binding = held.entry((server.clone(), team.clone())).or_default();
        Ok(match binding.own_key(presented) {
            Ok(next) => {
                *binding = next;
                OwnAdmission::Admitted
            }
            Err(Refused::Unsigned) => OwnAdmission::Unsigned,
            Err(_) => OwnAdmission::OtherKey,
        })
    }
}
