//! A team's own bucket (decision 0046): where the control plane keeps its connection (`StorageStore`), and how
//! a bucket is opened to be checked and used (`Buckets`).

use std::future::Future;

use weft_domain::{BucketPlace, StorageConnection, TeamId};

use crate::BlobStore;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StorageStoreError {
    #[error("storage connections are unavailable: {0}")]
    Unavailable(String),
}

/// One bucket connection per team (decision 0041): another team's is never read, replaced or removed.
///
/// - `connect` keeps a team's connection, replacing its earlier one.
/// - `connection` reads a team's, if it has one; `disconnect` forgets it and says whether there was one.
/// - `connected` names every team that has one, in the order of their ids.
pub trait StorageStore: Send + Sync {
    fn connect(
        &self,
        connection: StorageConnection,
    ) -> impl Future<Output = Result<(), StorageStoreError>> + Send;

    fn connection(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Option<StorageConnection>, StorageStoreError>> + Send;

    fn disconnect(&self, team: &TeamId) -> impl Future<Output = Result<bool, StorageStoreError>> + Send;

    fn connected(&self) -> impl Future<Output = Result<Vec<TeamId>, StorageStoreError>> + Send;
}

/// Opens a bucket with an access key and its secret, keeping every object under the place's prefix. Opening
/// sends nothing: a bucket that does not exist, or a key it refuses, shows on the first request. An opened bucket
/// also signs URLs for clients to reach its blobs themselves (decision 0058).
pub trait Buckets: Send + Sync {
    type Store: BlobStore + Send + Sync + 'static;

    /// `Err` says why the place cannot be addressed at all. `team` is whose bucket it is: calls to a place a team named
    /// are counted as that team's, so one that answers nothing holds up no other's.
    fn open(
        &self,
        team: &TeamId,
        place: &BucketPlace,
        access_key: &str,
        secret: &str,
    ) -> Result<Self::Store, String>;
}
