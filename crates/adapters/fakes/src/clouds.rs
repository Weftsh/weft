//! Cloud accounts and the servers created in them, in memory, each a team's.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use weft_domain::{CloudAccount, CloudKind, CloudServer, ScalingMode, ServerId, TeamId};
use weft_ports::{CloudStore, CloudStoreError};

use crate::lock;

#[derive(Debug, Default)]
pub struct MemoryClouds {
    accounts: Mutex<BTreeMap<(TeamId, CloudKind), CloudAccount>>,
    servers: Mutex<BTreeMap<ServerId, CloudServer>>,
}

impl CloudStore for MemoryClouds {
    async fn connect(&self, account: CloudAccount) -> Result<(), CloudStoreError> {
        lock(&self.accounts).insert((account.team.clone(), account.kind), account);
        Ok(())
    }

    async fn accounts(&self, team: &TeamId) -> Result<Vec<CloudAccount>, CloudStoreError> {
        Ok(lock(&self.accounts).values().filter(|a| &a.team == team).cloned().collect())
    }

    async fn teams(&self) -> Result<Vec<TeamId>, CloudStoreError> {
        let teams: BTreeSet<TeamId> = lock(&self.accounts).keys().map(|(team, _)| team.clone()).collect();
        Ok(teams.into_iter().collect())
    }

    async fn disconnect(&self, team: &TeamId, kind: CloudKind) -> Result<bool, CloudStoreError> {
        Ok(lock(&self.accounts).remove(&(team.clone(), kind)).is_some())
    }

    async fn reserve(&self, server: CloudServer, max: u32) -> Result<bool, CloudStoreError> {
        let mut servers = lock(&self.servers);
        let kept = servers.values().filter(|s| s.team == server.team && s.kind == server.kind).count();
        if u32::try_from(kept).unwrap_or(u32::MAX) >= max {
            return Ok(false);
        }
        servers.insert(server.id.clone(), server);
        Ok(true)
    }

    async fn created(&self, server: CloudServer) -> Result<(), CloudStoreError> {
        let mut servers = lock(&self.servers);
        if servers.get(&server.id).is_none_or(|kept| kept.team == server.team) {
            servers.insert(server.id.clone(), server);
        }
        Ok(())
    }

    async fn set_scaling(
        &self,
        team: &TeamId,
        kind: CloudKind,
        mode: ScalingMode,
    ) -> Result<bool, CloudStoreError> {
        let mut accounts = lock(&self.accounts);
        let Some(account) = accounts.get_mut(&(team.clone(), kind)) else { return Ok(false) };
        account.scaling = mode;
        Ok(true)
    }

    async fn servers(&self, team: &TeamId) -> Result<Vec<CloudServer>, CloudStoreError> {
        Ok(lock(&self.servers).values().filter(|s| &s.team == team).cloned().collect())
    }

    async fn forget(&self, team: &TeamId, server: &ServerId) -> Result<bool, CloudStoreError> {
        let mut servers = lock(&self.servers);
        if servers.get(server).is_some_and(|s| &s.team == team) {
            servers.remove(server);
            return Ok(true);
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::cloud_store_contract!((MemoryClouds::default(), ()));
}
