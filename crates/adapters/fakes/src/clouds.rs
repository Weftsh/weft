//! Cloud accounts and the servers created in them, in memory.

use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{CloudAccount, CloudKind, CloudServer, ServerId};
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

    async fn created(&self, server: CloudServer) -> Result<(), CloudStoreError> {
        lock(&self.servers).insert(server.id.clone(), server);
        Ok(())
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
