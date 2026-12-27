//! Cloud accounts and the servers created in them, in memory, each a team's.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use weft_domain::{
    CloudAccount, CloudKind, CloudServer, MonthlyPrice, ScalingMode, ServerCap, ServerId, TeamId,
};
use weft_ports::{CloudStore, CloudStoreError, Disconnected, LimitSet, Reserved};

use crate::lock;

/// Every change that weighs servers against a limit takes `accounts` and then `servers`, so it is one step, as the
/// Postgres store's advisory lock makes it.
#[derive(Debug, Default)]
pub struct MemoryClouds {
    pub(crate) accounts: Mutex<BTreeMap<(TeamId, CloudKind), CloudAccount>>,
    servers: Mutex<BTreeMap<ServerId, CloudServer>>,
    /// How often one team's servers were read.
    looks: crate::reads::Reads,
    unread: AtomicBool,
}

impl MemoryClouds {
    /// How often the servers made for one team were read.
    pub fn looks(&self) -> usize {
        self.looks.so_far()
    }

    /// Whether no accounts can be read from now on, as when a store fails part of the way through a pass.
    pub fn fail_accounts(&self, failing: bool) {
        self.unread.store(failing, Ordering::Relaxed);
    }
}

fn kept(servers: &BTreeMap<ServerId, CloudServer>, team: &TeamId, kind: CloudKind) -> u32 {
    let count = servers.values().filter(|s| &s.team == team && s.kind == kind).count();
    u32::try_from(count).unwrap_or(u32::MAX)
}

impl CloudStore for MemoryClouds {
    async fn connect(&self, account: CloudAccount) -> Result<LimitSet, CloudStoreError> {
        let mut accounts = lock(&self.accounts);
        let running = kept(&lock(&self.servers), &account.team, account.kind);
        if running > account.max_servers {
            return Ok(LimitSet::BelowServers(running));
        }
        accounts.insert((account.team.clone(), account.kind), account);
        Ok(LimitSet::Set)
    }

    async fn accounts(&self, team: &TeamId) -> Result<Vec<CloudAccount>, CloudStoreError> {
        if self.unread.load(Ordering::Relaxed) {
            return Err(CloudStoreError::Unavailable("the fake clouds were told to fail".to_owned()));
        }
        Ok(lock(&self.accounts).values().filter(|a| &a.team == team).cloned().collect())
    }

    async fn teams(&self) -> Result<Vec<TeamId>, CloudStoreError> {
        let teams: BTreeSet<TeamId> = lock(&self.accounts).keys().map(|(team, _)| team.clone()).collect();
        Ok(teams.into_iter().collect())
    }

    async fn disconnect(&self, team: &TeamId, kind: CloudKind) -> Result<Disconnected, CloudStoreError> {
        let mut accounts = lock(&self.accounts);
        if kept(&lock(&self.servers), team, kind) > 0 {
            return Ok(Disconnected::HasServers);
        }
        let there = accounts.remove(&(team.clone(), kind)).is_some();
        Ok(if there { Disconnected::Done } else { Disconnected::NoAccount })
    }

    /// Counts against `cap` the servers it holds itself: those that called in or were connected are in another store
    /// here, where Postgres counts all of them in one step.
    async fn reserve(
        &self,
        server: CloudServer,
        cap: Option<ServerCap>,
    ) -> Result<Reserved, CloudStoreError> {
        let accounts = lock(&self.accounts);
        let Some(account) = accounts.get(&(server.team.clone(), server.kind)) else {
            return Ok(Reserved::AtLimit);
        };
        let mut servers = lock(&self.servers);
        if kept(&servers, &server.team, server.kind) >= account.max_servers {
            return Ok(Reserved::AtLimit);
        }
        let held = servers.values().filter(|s| s.team == server.team).count() as u64;
        if let Some(Err(why)) = cap.map(|cap| cap.one_more(held)) {
            return Ok(Reserved::NeedsPlan(why));
        }
        servers.insert(server.id.clone(), server);
        Ok(Reserved::Kept)
    }

    async fn set_limit(
        &self,
        read: &CloudAccount,
        max: u32,
        price: Option<MonthlyPrice>,
    ) -> Result<LimitSet, CloudStoreError> {
        let mut accounts = lock(&self.accounts);
        let Some(account) = accounts.get_mut(&(read.team.clone(), read.kind)) else {
            return Ok(LimitSet::NoAccount);
        };
        let running = kept(&lock(&self.servers), &read.team, read.kind);
        if running > max {
            return Ok(LimitSet::BelowServers(running));
        }
        account.max_servers = max;
        if (&account.size, &account.region) == (&read.size, &read.region) {
            account.price = price;
        }
        Ok(LimitSet::Set)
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

    async fn set_size(
        &self,
        read: &CloudAccount,
        size: Option<String>,
        price: Option<MonthlyPrice>,
    ) -> Result<bool, CloudStoreError> {
        let mut accounts = lock(&self.accounts);
        let account = accounts.get_mut(&(read.team.clone(), read.kind));
        let Some(account) = account.filter(|account| account.region == read.region) else { return Ok(false) };
        account.size = size;
        account.price = price;
        Ok(true)
    }

    async fn servers(&self, team: &TeamId) -> Result<Vec<CloudServer>, CloudStoreError> {
        self.looks.one_more();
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
