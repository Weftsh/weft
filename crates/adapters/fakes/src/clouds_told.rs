//! A server made in a cloud account recorded, freed or forgotten in memory, with the word that tells of it: the word
//! written in the activity log under its lock while the servers are held, so that both are made or neither
//! (`specs/tla/StepTold.tla`).

use weft_domain::{CloudServer, MachineId, ServerId, TeamId};
use weft_ports::{CloudStoreError, TellsOfClouds, Word};

use crate::{MemoryActivity, MemoryClouds, lock};

impl MemoryClouds {
    /// `CloudStore::forget`; `unmade`, only while the server's row has no machine; with `told`, told of in the same step.
    /// The word is written before the row goes: one that cannot be written leaves it.
    pub(crate) fn forgotten(
        &self,
        team: &TeamId,
        server: &ServerId,
        unmade: bool,
        told: Option<(&MemoryActivity, &Word)>,
    ) -> Result<bool, CloudStoreError> {
        let mut servers = lock(&self.servers);
        let goes = |kept: &CloudServer| &kept.team == team && !(unmade && kept.machine.is_some());
        if !servers.get(server).is_some_and(goes) {
            return Ok(false);
        }
        if let Some((activity, word)) = told {
            activity.say(word).map_err(CloudStoreError::Unavailable)?;
        }
        servers.remove(server);
        Ok(true)
    }
}

impl TellsOfClouds<MemoryActivity> for MemoryClouds {
    async fn created_telling(
        &self,
        activity: &MemoryActivity,
        team: &TeamId,
        server: &ServerId,
        machine: &MachineId,
        word: &Word,
    ) -> Result<bool, CloudStoreError> {
        let mut servers = lock(&self.servers);
        let reserved = |kept: &&mut CloudServer| &kept.team == team && kept.machine.is_none();
        let Some(kept) = servers.get_mut(server).filter(reserved) else { return Ok(false) };
        activity.say(word).map_err(CloudStoreError::Unavailable)?;
        kept.machine = Some(machine.clone());
        Ok(true)
    }

    async fn freed_telling(
        &self,
        activity: &MemoryActivity,
        team: &TeamId,
        server: &ServerId,
        word: &Word,
    ) -> Result<bool, CloudStoreError> {
        self.forgotten(team, server, true, Some((activity, word)))
    }

    async fn forget_telling(
        &self,
        activity: &MemoryActivity,
        team: &TeamId,
        server: &ServerId,
        word: &Word,
    ) -> Result<bool, CloudStoreError> {
        self.forgotten(team, server, false, Some((activity, word)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::tells_of_clouds_contract!(((MemoryClouds::default(), MemoryActivity::default()), ()));
}
