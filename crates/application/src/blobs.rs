//! A project's blobs (decision 0058), in its team's own bucket at `blobs/<project id>/<path>`: URLs signed for a
//! client to put or fetch one file itself, never carrying a byte through the control plane, and listings and removals
//! made here.

use weft_domain::{
    BlobError, BlobPath, MOST_LISTED, ProjectId, Timestamp, UPLOAD_LASTS, blob_prefix, url_lasts,
};
use weft_ports::{BlobStore, Clock, SignedFor, SignedUrl, StoreError};

use crate::storage::StorageError;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BlobsError {
    #[error(
        "blobs live in the team's own bucket, and none is connected: connect one with `weft storage connect`"
    )]
    NoBucket,
    #[error(transparent)]
    Invalid(#[from] BlobError),
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// A file as a listing shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blob {
    pub path: BlobPath,
    pub size: u64,
    pub modified: Option<Timestamp>,
}

/// The first files under a prefix, by path, and whether more matched.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BlobListing {
    pub blobs: Vec<Blob>,
    pub more: bool,
}

/// One project's blobs, in its team's bucket as opened.
#[derive(Debug)]
pub struct Blobs<'a, B, C: ?Sized> {
    pub bucket: B,
    pub project: ProjectId,
    pub clock: &'a C,
}

impl<B: BlobStore, C: Clock + ?Sized> Blobs<'_, B, C> {
    /// A URL to `PUT` the file at `path` to, for 15 minutes.
    pub fn upload(&self, path: &str) -> Result<(BlobPath, SignedUrl), BlobsError> {
        let path = BlobPath::parse(path)?;
        let signed =
            self.bucket.sign(SignedFor::Put, &path.key(&self.project), UPLOAD_LASTS, self.clock.now());
        Ok((path, signed))
    }

    /// A URL to `GET` the file at `path` from, for `expires` seconds (written as text), or an hour.
    pub fn url(&self, path: &str, expires: Option<&str>) -> Result<(BlobPath, SignedUrl), BlobsError> {
        let path = BlobPath::parse(path)?;
        let asked =
            expires.map(|text| text.trim().parse::<u64>().map_err(|_| BlobError::Lasts)).transpose()?;
        let lasts = url_lasts(asked)?;
        let signed = self.bucket.sign(SignedFor::Get, &path.key(&self.project), lasts, self.clock.now());
        Ok((path, signed))
    }

    /// The first files whose paths start with `prefix`, by path.
    pub async fn list(&self, prefix: &str) -> Result<BlobListing, BlobsError> {
        let listed = self.bucket.list_sized(&blob_prefix(&self.project, prefix)?, MOST_LISTED).await?;
        let blobs = listed
            .blobs
            .into_iter()
            .filter_map(|info| {
                let path = BlobPath::of(&self.project, &info.key)?;
                Some(Blob { path, size: info.size, modified: info.modified })
            })
            .collect();
        Ok(BlobListing { blobs, more: listed.more })
    }

    /// Removes the file at `path`; one that is not there is removed too.
    pub async fn delete(&self, path: &str) -> Result<BlobPath, BlobsError> {
        let path = BlobPath::parse(path)?;
        self.bucket.delete(&path.key(&self.project)).await?;
        Ok(path)
    }
}

#[cfg(test)]
#[path = "blobs_tests.rs"]
mod tests;
