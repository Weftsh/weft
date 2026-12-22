//! A team's own bucket (PRD, "Bring your own S3"; decision 0046). Connecting opens the bucket with the key it was
//! given and runs the write, read and delete check before anything is kept, so a key that lacks a permission is
//! never saved; the secret is sealed to the team and to the bucket it opens, and is opened again only to hand it
//! to the team's own servers.

use std::fmt;

use weft_domain::{BucketError, BucketPlace, StorageConnection, TeamId, check_bucket_keys};
use weft_ports::{Buckets, Clock, Sealer, StorageStore, StorageStoreError};

use crate::{StorageCheckError, check_storage};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StorageError {
    #[error(transparent)]
    Invalid(#[from] BucketError),
    #[error("the bucket cannot be addressed: {0}")]
    Unaddressable(String),
    #[error(transparent)]
    Check(#[from] StorageCheckError),
    #[error(transparent)]
    Unavailable(#[from] StorageStoreError),
    #[error(
        "the bucket's secret does not open: it was sealed under another WEFT_SECRET_KEY; connect it again"
    )]
    Sealed,
}

/// What a team's servers are handed: where its bucket is and the key that opens it.
#[derive(Clone, PartialEq, Eq)]
pub struct BucketAccess {
    pub place: BucketPlace,
    pub access_key: String,
    pub secret: String,
}

impl fmt::Debug for BucketAccess {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BucketAccess").field("place", &self.place).finish_non_exhaustive()
    }
}

/// One team's bucket.
#[derive(Debug)]
pub struct Storage<'a, S: ?Sized, X: ?Sized, C: ?Sized> {
    pub team: &'a TeamId,
    pub store: &'a S,
    pub sealer: &'a X,
    pub clock: &'a C,
}

impl<S: StorageStore + ?Sized, X: Sealer + ?Sized, C: Clock + ?Sized> Storage<'_, S, X, C> {
    /// Checks the bucket at `place` with `access_key` and `secret`, and keeps it as the team's, replacing any
    /// earlier one. A check that fails keeps nothing, and says which permission the key lacks.
    pub async fn connect(
        &self,
        buckets: &impl Buckets,
        place: BucketPlace,
        access_key: &str,
        secret: &str,
    ) -> Result<StorageConnection, StorageError> {
        check_bucket_keys(access_key, secret)?;
        let (access_key, secret) = (access_key.trim(), secret.trim());
        let bucket =
            buckets.open(self.team, &place, access_key, secret).map_err(StorageError::Unaddressable)?;
        check_storage(&bucket, self.clock).await?;
        let sealed_secret = self.sealer.seal(secret, &secret_context(self.team, &place, access_key));
        let connection = StorageConnection {
            team: self.team.clone(),
            place,
            access_key: access_key.to_owned(),
            sealed_secret,
            connected_at: self.clock.now(),
        };
        self.store.connect(connection.clone()).await?;
        Ok(connection)
    }

    pub async fn connection(&self) -> Result<Option<StorageConnection>, StorageError> {
        Ok(self.store.connection(self.team).await?)
    }

    /// Forgets the team's bucket; servers keep their objects on disk from their next job. Says whether there was
    /// one. What is in the bucket stays there: it is the team's.
    pub async fn disconnect(&self) -> Result<bool, StorageError> {
        Ok(self.store.disconnect(self.team).await?)
    }

    /// The team's bucket with its secret opened, for the team's own servers.
    pub async fn access(&self) -> Result<Option<BucketAccess>, StorageError> {
        let Some(connection) = self.store.connection(self.team).await? else {
            return Ok(None);
        };
        let context = secret_context(self.team, &connection.place, &connection.access_key);
        let secret =
            self.sealer.open(&connection.sealed_secret, &context).map_err(|_| StorageError::Sealed)?;
        Ok(Some(BucketAccess { place: connection.place, access_key: connection.access_key, secret }))
    }

    /// The team's bucket, opened with its key: what blobs are signed and listed with (decision 0058). `None` when
    /// the team has none.
    pub async fn open<B: Buckets>(&self, buckets: &B) -> Result<Option<B::Store>, StorageError> {
        let Some(access) = self.access().await? else {
            return Ok(None);
        };
        let opened = buckets.open(self.team, &access.place, &access.access_key, &access.secret);
        opened.map(Some).map_err(StorageError::Unaddressable)
    }
}

/// What a secret is sealed to: its team, and the bucket and key it opens, so a sealed secret moved onto another
/// team's row, or another bucket's, does not open.
pub(crate) fn secret_context(team: &TeamId, place: &BucketPlace, access_key: &str) -> String {
    format!("bucket-secret/{}/{}/{}/{access_key}", team.as_str(), place.endpoint, place.bucket)
}

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;
