//! Each team's own bucket as the control plane opens it (decision 0046): over S3, held to public addresses unless
//! the operator allows private ones, or in memory for tests; and the `Storage` use case over the team's store.

use std::sync::Arc;

use weft_adapter_fakes::{FakeBuckets, MemoryStore};
use weft_adapter_s3::{S3Location, S3Store};
use weft_application::Storage;
use weft_domain::{BucketPlace, ObjectKey, TeamId};
use weft_ports::{BlobStore, Buckets, Clock, Listed, ObjectStore, Sealer, SignedFor, SignedUrl, StoreError};

use crate::state::{AppState, Stores};
use crate::team_turns::TeamTurns;

/// The most calls to one team's bucket under way at once, and to every team's: half the threads tokio runs blocking work
/// on (512), which sign-in, DNS lookups and every vendor's calls share with them.
const EACH_TEAM: usize = 8;
const ALL_TEAMS: usize = 256;

/// How buckets are opened.
#[derive(Debug, Clone)]
pub enum Opener {
    /// Over the S3 API; `private` also reaches addresses that are not on the public internet. Each team's calls take
    /// turns: every one holds a thread of the process's for as long as the bucket keeps it waiting.
    S3 { private: bool, turns: Arc<TeamTurns> },
    /// In memory, for tests.
    Fake(Arc<FakeBuckets>),
}

/// A bucket as opened.
#[derive(Debug)]
pub enum Opened {
    S3(Box<S3Store>),
    Fake(Arc<MemoryStore>),
}

impl Opener {
    pub(crate) fn s3(private: bool) -> Self {
        Self::S3 { private, turns: Arc::new(TeamTurns::new(EACH_TEAM, ALL_TEAMS)) }
    }
}

impl Buckets for Opener {
    type Store = Opened;

    fn open(
        &self,
        team: &TeamId,
        place: &BucketPlace,
        access_key: &str,
        secret: &str,
    ) -> Result<Opened, String> {
        match self {
            Self::S3 { private, turns } => {
                let location = S3Location {
                    endpoint: place.endpoint.clone(),
                    region: place.region.clone(),
                    bucket: place.bucket.clone(),
                };
                let store =
                    S3Store::new(&location, access_key, secret, &place.prefix).map_err(|e| e.to_string())?;
                let store = if *private { store } else { store.only_to(weft_domain::is_public) };
                Ok(Opened::S3(Box::new(store.taking_turns(turns.of(team)))))
            }
            Self::Fake(buckets) => buckets.open(team, place, access_key, secret).map(Opened::Fake),
        }
    }
}

impl ObjectStore for Opened {
    async fn put(&self, key: &ObjectKey, bytes: Vec<u8>) -> Result<(), StoreError> {
        match self {
            Self::S3(store) => store.put(key, bytes).await,
            Self::Fake(store) => store.put(key, bytes).await,
        }
    }

    async fn get_at_most(&self, key: &ObjectKey, most: u64) -> Result<Option<Vec<u8>>, StoreError> {
        match self {
            Self::S3(store) => store.get_at_most(key, most).await,
            Self::Fake(store) => store.get_at_most(key, most).await,
        }
    }

    async fn delete(&self, key: &ObjectKey) -> Result<(), StoreError> {
        match self {
            Self::S3(store) => store.delete(key).await,
            Self::Fake(store) => store.delete(key).await,
        }
    }

    async fn list(&self, prefix: &str) -> Result<Vec<ObjectKey>, StoreError> {
        match self {
            Self::S3(store) => store.list(prefix).await,
            Self::Fake(store) => store.list(prefix).await,
        }
    }

    async fn put_file(&self, key: &ObjectKey, from: &std::path::Path) -> Result<(), StoreError> {
        match self {
            Self::S3(store) => store.put_file(key, from).await,
            Self::Fake(store) => store.put_file(key, from).await,
        }
    }

    async fn get_file(&self, key: &ObjectKey, to: &std::path::Path) -> Result<bool, StoreError> {
        match self {
            Self::S3(store) => store.get_file(key, to).await,
            Self::Fake(store) => store.get_file(key, to).await,
        }
    }
}

impl BlobStore for Opened {
    fn sign(
        &self,
        method: SignedFor,
        key: &ObjectKey,
        lasts: std::time::Duration,
        now: weft_domain::Timestamp,
    ) -> SignedUrl {
        match self {
            Self::S3(store) => store.sign(method, key, lasts, now),
            Self::Fake(store) => store.sign(method, key, lasts, now),
        }
    }

    async fn list_sized(&self, prefix: &str, most: usize) -> Result<Listed, StoreError> {
        match self {
            Self::S3(store) => store.list_sized(prefix, most).await,
            Self::Fake(store) => store.list_sized(prefix, most).await,
        }
    }
}

impl<S: Stores> AppState<S> {
    /// `team`'s own bucket (decision 0046).
    pub fn storage<'a>(&'a self, team: &'a TeamId) -> Storage<'a, S::Storage, dyn Sealer, dyn Clock> {
        Storage { team, store: &self.storage, sealer: &*self.sealer, clock: &*self.clock }
    }

    /// Opens buckets from `buckets`, in memory, instead of over S3.
    #[must_use]
    pub fn with_buckets(mut self, buckets: Arc<FakeBuckets>) -> Self {
        self.buckets = Opener::Fake(buckets);
        self
    }
}
