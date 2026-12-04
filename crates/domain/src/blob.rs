//! Blobs (decision 0058): files a project keeps in its team's own bucket, at `blobs/<project id>/<path>`, moved
//! straight between the client and the bucket by URLs signed for one method on one file.

use std::time::Duration;

use crate::ids::ProjectId;
use crate::storage::{BucketArea, ObjectKey, valid_segment};

/// The longest path, in bytes: with the area and the project's id in front, a key stays within S3's 1,024.
pub const MOST_PATH_BYTES: usize = 900;

/// How long an upload URL is good for: long enough for a large file to start moving.
pub const UPLOAD_LASTS: Duration = Duration::from_secs(15 * 60);

/// How long a download URL is good for when nobody says, and the longest it may be (S3's own limit).
pub const URL_LASTS: Duration = Duration::from_secs(60 * 60);
pub const MOST_URL_LASTS: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The most blobs one listing shows.
pub const MOST_LISTED: usize = 1000;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BlobError {
    #[error("a blob needs a path, such as avatars/ada.png")]
    Empty,
    #[error("a blob's path is at most {MOST_PATH_BYTES} bytes")]
    TooLong,
    #[error(
        "`{0}` is not a part of a blob's path: use letters, digits, `.`, `_`, `-` and `=`, with parts separated by \
         `/`, none empty or starting with `.`"
    )]
    BadPart(String),
    #[error("a prefix is the start of a path, such as avatars/, in the letters a path takes")]
    BadPrefix,
    #[error("a signed URL lasts from 1 second to 7 days (604800 seconds)")]
    Lasts,
}

/// Where a blob is within its project: `avatars/ada.png`. Its parts are an object key's, so a blob's key can never
/// climb out of its project.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlobPath(String);

impl BlobPath {
    pub fn parse(text: &str) -> Result<Self, BlobError> {
        if text.is_empty() {
            return Err(BlobError::Empty);
        }
        if text.len() > MOST_PATH_BYTES {
            return Err(BlobError::TooLong);
        }
        if let Some(part) = text.split('/').find(|part| !valid_segment(part)) {
            return Err(BlobError::BadPart(part.to_owned()));
        }
        Ok(Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Its key in the bucket: `blobs/<project>/<path>`. An id and a path are valid key segments, and together
    /// within the limit (6 + 64 + 1 + 900 bytes), so the key is one `ObjectKey::parse` would accept.
    pub fn key(&self, project: &ProjectId) -> ObjectKey {
        ObjectKey::trusted(format!("{}{project}/{}", BucketArea::Blobs.prefix(), self.0))
    }

    /// The path of `key` within `project`'s blobs, or `None` for a key that is not one of them.
    pub fn of(project: &ProjectId, key: &ObjectKey) -> Option<Self> {
        let path = key.as_str().strip_prefix(BucketArea::Blobs.prefix())?.strip_prefix(project.as_str())?;
        Self::parse(path.strip_prefix('/')?).ok()
    }
}

impl std::fmt::Display for BlobPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a listing of `project`'s blobs asks the bucket for: every key starting `blobs/<project>/<prefix>`. A prefix
/// may end part-way through a part (`avatars/a`), and is empty to list them all.
pub fn blob_prefix(project: &ProjectId, prefix: &str) -> Result<String, BlobError> {
    let fits = prefix.len() <= MOST_PATH_BYTES
        && !prefix.starts_with('/')
        && !prefix.contains("//")
        && prefix.split('/').all(|part| part.is_empty() || valid_segment(part));
    if !fits {
        return Err(BlobError::BadPrefix);
    }
    Ok(format!("{}{project}/{prefix}", BucketArea::Blobs.prefix()))
}

/// How long a download URL lasts: `asked` seconds, from 1 to 7 days', or an hour when nobody says.
pub fn url_lasts(asked: Option<u64>) -> Result<Duration, BlobError> {
    let Some(seconds) = asked else { return Ok(URL_LASTS) };
    let lasts = Duration::from_secs(seconds);
    if seconds == 0 || lasts > MOST_URL_LASTS { Err(BlobError::Lasts) } else { Ok(lasts) }
}

#[cfg(test)]
#[path = "blob_tests.rs"]
mod tests;
