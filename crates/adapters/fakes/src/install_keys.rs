//! How far each server's install keys have gone, and the call key bound to it, in memory (decisions 0180, 0181).

use weft_domain::call_key::Refused;
use weft_domain::{ServerId, TeamId, Timestamp};
use weft_ports::{InstallAdmission, InstallKeyStore, OwnAdmission, ServerStore, ServerStoreError};

use crate::{MemoryServers, lock};

impl InstallKeyStore for MemoryServers {
    async fn admit(
        &self,
        server: &ServerId,
        team: &TeamId,
        stamp: u64,
        key: &str,
        there: Option<Timestamp>,
    ) -> Result<InstallAdmission, ServerStoreError> {
        if self.retired(server).await? {
            return Ok(InstallAdmission::Retired);
        }
        let mut held = lock(&self.8);
        let binding = held.entry((server.clone(), team.clone())).or_default();
        Ok(match binding.admit_install(stamp, key) {
            Ok(next) => {
                *binding = next;
                self.still_there(server, team, there);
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
        there: Option<Timestamp>,
    ) -> Result<OwnAdmission, ServerStoreError> {
        if self.retired(server).await? {
            return Ok(OwnAdmission::Retired);
        }
        let mut held = lock(&self.8);
        let binding = held.entry((server.clone(), team.clone())).or_default();
        Ok(match binding.own_key(presented) {
            Ok(next) => {
                *binding = next;
                self.still_there(server, team, there);
                OwnAdmission::Admitted
            }
            Err(Refused::Unsigned) => OwnAdmission::Unsigned,
            Err(_) => OwnAdmission::OtherKey,
        })
    }
}

impl MemoryServers {
    /// `team`'s `server` made an admitted call at `there`, if it says so.
    fn still_there(&self, server: &ServerId, team: &TeamId, there: Option<Timestamp>) {
        let mut servers = lock(&self.0);
        if let (Some(record), Some(there)) = (servers.get_mut(server), there)
            && record.team == *team
        {
            record.last_seen = record.last_seen.max(there);
        }
    }
}
