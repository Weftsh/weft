//! A server made in a cloud account kept or forgotten in memory, with the word that tells of it or without: the word
//! written in the activity log under its lock while the servers are held, so that both are made or neither
//! (`specs/tla/StepTold.tla`).

use weft_domain::{CloudServer, ServerId, TeamId};
use weft_ports::{CloudStoreError, TellsOfClouds, Word};

use crate::{MemoryActivity, MemoryClouds, lock};

/// The word of a step, and the log it is written in.
type Told<'a> = Option<(&'a MemoryActivity, &'a Word)>;

/// Writes the word, if there is one, before anything is changed: one that cannot be written leaves all as it was.
fn say(told: Told<'_>) -> Result<(), CloudStoreError> {
    told.map_or(Ok(()), |(activity, word)| activity.say(word)).map_err(CloudStoreError::Unavailable)
}

impl MemoryClouds {
    /// `CloudStore::forget`; with `told`, told of in the same step.
    pub(crate) fn forgotten(
        &self,
        team: &TeamId,
        server: &ServerId,
        told: Told<'_>,
    ) -> Result<bool, CloudStoreError> {
        let mut servers = lock(&self.servers);
        if servers.get(server).is_none_or(|kept| &kept.team != team) {
            return Ok(false);
        }
        say(told)?;
        servers.remove(server);
        Ok(true)
    }

    /// `CloudStore::created`, and whether it kept `server`; with `told`, only where the server's row has no machine yet,
    /// and told of in the same step.
    pub(crate) fn made(&self, server: CloudServer, told: Told<'_>) -> Result<bool, CloudStoreError> {
        let mut servers = lock(&self.servers);
        let stays =
            |kept: &CloudServer| kept.team != server.team || (told.is_some() && kept.machine.is_some());
        if servers.get(&server.id).is_some_and(stays) {
            return Ok(false);
        }
        say(told)?;
        servers.insert(server.id.clone(), server);
        Ok(true)
    }
}

impl TellsOfClouds<MemoryActivity> for MemoryClouds {
    async fn forget_telling(
        &self,
        activity: &MemoryActivity,
        team: &TeamId,
        server: &ServerId,
        word: &Word,
    ) -> Result<bool, CloudStoreError> {
        self.forgotten(team, server, Some((activity, word)))
    }

    async fn created_telling(
        &self,
        activity: &MemoryActivity,
        server: CloudServer,
        word: &Word,
    ) -> Result<bool, CloudStoreError> {
        self.made(server, Some((activity, word)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::tells_of_clouds_contract!(((MemoryClouds::default(), MemoryActivity::default()), ()));
}
