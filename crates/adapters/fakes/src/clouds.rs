//! Cloud accounts and the servers created in them, in memory.

use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{CloudAccount, CloudKind, CloudServer, ScalingMode, ServerId};
use weft_ports::{CloudStore, CloudStoreError};

use crate::lock;

#[derive(Debug, Default)]
pub struct MemoryClouds {
    accounts: Mutex<BTreeMap<CloudKind, CloudAccount>>,
    servers: Mutex<BTreeMap<ServerId, CloudServer>>,
}

impl CloudStore for MemoryClouds {
    async fn connect(&self, account: CloudAccount) -> Result<(), CloudStoreError> {
        lock(&self.accounts).insert(account.kind, account);
        Ok(())
    }

    async fn accounts(&self) -> Result<Vec<CloudAccount>, CloudStoreError> {
        Ok(lock(&self.accounts).values().cloned().collect())
    }

    async fn disconnect(&self, kind: CloudKind) -> Result<bool, CloudStoreError> {
        Ok(lock(&self.accounts).remove(&kind).is_some())
    }

    async fn reserve(&self, server: CloudServer, max: u32) -> Result<bool, CloudStoreError> {
        let mut servers = lock(&self.servers);
        let kept = servers.values().filter(|s| s.kind == server.kind).count();
        if u32::try_from(kept).unwrap_or(u32::MAX) >= max {
            return Ok(false);
        }
        servers.insert(server.id.clone(), server);
        Ok(true)
    }

    async fn created(&self, server: CloudServer) -> Result<(), CloudStoreError> {
        lock(&self.servers).insert(server.id.clone(), server);
        Ok(())
    }

    async fn set_scaling(&self, kind: CloudKind, mode: ScalingMode) -> Result<bool, CloudStoreError> {
        let mut accounts = lock(&self.accounts);
        let Some(account) = accounts.get_mut(&kind) else { return Ok(false) };
        account.scaling = mode;
        Ok(true)
    }

    async fn servers(&self) -> Result<Vec<CloudServer>, CloudStoreError> {
        Ok(lock(&self.servers).values().cloned().collect())
    }

    async fn forget(&self, server: &ServerId) -> Result<bool, CloudStoreError> {
        Ok(lock(&self.servers).remove(server).is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::cloud_store_contract!((MemoryClouds::default(), ()));
}
