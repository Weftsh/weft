//! A team's bucket connection kept in memory (`MemoryStorage`), and buckets that live in memory too
//! (`FakeBuckets`): a test makes one, says what its policy refuses, and the control plane opens it by name.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use weft_domain::{BucketPlace, StorageConnection, TeamId};
use weft_ports::{Buckets, ConnectionOfEach, StorageStore, StorageStoreError};

use crate::{MemoryStore, lock};

#[derive(Debug, Default)]
pub struct MemoryStorage {
    pub(crate) connections: Mutex<BTreeMap<TeamId, StorageConnection>>,
    failing: AtomicBool,
    /// The team whose connection does not read back.
    unread: Mutex<Option<TeamId>>,
}

impl MemoryStorage {
    /// Whether no connection can be read from now on: as when Postgres goes away.
    pub fn fail(&self, failing: bool) {
        self.failing.store(failing, Ordering::Relaxed);
    }

    /// `team`'s connection does not read back from now on, as a row an earlier fault left; the others' do.
    pub fn fail_for(&self, team: &TeamId) {
        *lock(&self.unread) = Some(team.clone());
    }

    fn reached(&self) -> Result<(), StorageStoreError> {
        if self.failing.load(Ordering::Relaxed) {
            return Err(StorageStoreError::Unavailable("the connection was lost".to_owned()));
        }
        Ok(())
    }
}

impl StorageStore for MemoryStorage {
    async fn connect(&self, connection: StorageConnection) -> Result<(), StorageStoreError> {
        lock(&self.connections).insert(connection.team.clone(), connection);
        Ok(())
    }

    async fn connection(&self, team: &TeamId) -> Result<Option<StorageConnection>, StorageStoreError> {
        self.reached()?;
        if lock(&self.unread).as_ref() == Some(team) {
            return Err(StorageStoreError::Unavailable("the row does not read back".to_owned()));
        }
        Ok(lock(&self.connections).get(team).cloned())
    }

    /// One read, as Postgres makes it: gone away, it answers for no team.
    async fn connections_of(&self, teams: &[TeamId]) -> Result<ConnectionOfEach, StorageStoreError> {
        self.reached()?;
        let mut each = ConnectionOfEach::new();
        for team in teams {
            each.insert(team.clone(), self.connection(team).await);
        }
        Ok(each)
    }

    async fn disconnect(&self, team: &TeamId) -> Result<bool, StorageStoreError> {
        Ok(lock(&self.connections).remove(team).is_some())
    }

    async fn connected(&self) -> Result<Vec<TeamId>, StorageStoreError> {
        self.reached()?;
        Ok(lock(&self.connections).keys().cloned().collect())
    }
}

/// Buckets by name, each with the one access key and secret that open it. Opening a bucket it does not have,
/// or with another key, gives a store that refuses everything, as S3 does a key it does not know.
#[derive(Debug, Default)]
pub struct FakeBuckets {
    buckets: Mutex<BTreeMap<String, FakeBucket>>,
    /// Opened with something that did not match: the store every such opening shares.
    nowhere: Arc<MemoryStore>,
}

/// A bucket, with the one key and secret that open it.
#[derive(Debug)]
struct FakeBucket {
    key: String,
    secret: String,
    store: Arc<MemoryStore>,
}

impl FakeBuckets {
    /// A bucket named `name` that `key` and `secret` open; the store is returned so a test can set what its
    /// policy refuses and read what was left in it.
    pub fn make(&self, name: &str, key: &str, secret: &str) -> Arc<MemoryStore> {
        let store = Arc::new(MemoryStore::default());
        let bucket = FakeBucket { key: key.to_owned(), secret: secret.to_owned(), store: Arc::clone(&store) };
        lock(&self.buckets).insert(name.to_owned(), bucket);
        store
    }
}

impl Buckets for FakeBuckets {
    type Store = Arc<MemoryStore>;

    fn open(
        &self,
        _team: &TeamId,
        place: &BucketPlace,
        access_key: &str,
        secret: &str,
    ) -> Result<Self::Store, String> {
        let buckets = lock(&self.buckets);
        Ok(match buckets.get(&place.bucket) {
            Some(bucket) if bucket.key == access_key && bucket.secret == secret => Arc::clone(&bucket.store),
            _ => {
                for operation in weft_ports::StoreOperation::ALL {
                    self.nowhere.deny(operation);
                }
                Arc::clone(&self.nowhere)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use weft_ports::{ObjectStore, StoreError, StoreOperation};
    use weft_testkit::block_on;

    use super::*;

    weft_testkit::storage_store_contract!((MemoryStorage::default(), ()));

    #[test]
    fn opens_a_bucket_only_with_its_own_key() {
        let buckets = FakeBuckets::default();
        let store = buckets.make("acme-weft", "AKIA", "s3cr3t");
        let place = BucketPlace::parse("https://s3.example", "auto", "acme-weft", None).unwrap();
        let key = weft_domain::ObjectKey::new(weft_domain::BucketArea::Cache, "x").unwrap();
        let team = TeamId::first();
        block_on(buckets.open(&team, &place, "AKIA", "s3cr3t").unwrap().put(&key, vec![1])).unwrap();
        assert_eq!(block_on(store.get(&key)), Ok(Some(vec![1])));
        let wrong = buckets.open(&team, &place, "AKIA", "guess").unwrap();
        assert_eq!(
            block_on(wrong.get(&key)),
            Err(StoreError::PermissionDenied { operation: StoreOperation::Get })
        );
    }
}
