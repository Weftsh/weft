//! Blobs (decision 0058): objects a client moves straight to and from the team's bucket, by URLs signed for it.

use std::future::Future;
use std::time::Duration;

use weft_domain::{ObjectKey, Timestamp};

use crate::{ObjectStore, StoreError};

/// What a signed URL lets its holder do: send the object (`PUT`) or fetch it (`GET`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignedFor {
    Put,
    Get,
}

impl SignedFor {
    /// The HTTP method the URL is for.
    pub const fn method(self) -> &'static str {
        match self {
            Self::Put => "PUT",
            Self::Get => "GET",
        }
    }
}

/// A URL anyone holding may use, for one method on one object, until `expires_at`.
#[derive(Clone, PartialEq, Eq)]
pub struct SignedUrl {
    pub url: String,
    pub expires_at: Timestamp,
}

/// The URL is the credential, so it is never shown by `{:?}`: a log line that prints one names its expiry alone.
impl std::fmt::Debug for SignedUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignedUrl").field("expires_at", &self.expires_at).finish_non_exhaustive()
    }
}

/// An object as a listing shows it: its key, its size in bytes and when it was last written, if the store says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobInfo {
    pub key: ObjectKey,
    pub size: u64,
    pub modified: Option<Timestamp>,
}

/// The first objects under a prefix, sorted by key, and whether more matched than were shown.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listed {
    pub blobs: Vec<BlobInfo>,
    pub more: bool,
}

/// A store a client reaches directly, by URLs it is handed.
///
/// - `sign` makes a URL that lets whoever holds it `PUT` or `GET` the object at `key`, and nothing else: not the
///   other method, not another key. It is good from `now` (the caller's clock) for `lasts`, to the second, and not
///   after `expires_at`. Signing sends nothing. A `PUT` replaces the object; a `GET` of a missing one answers 404.
/// - `list_sized` is `list` with each object's size and when it was written: at most `most` under `prefix`, sorted
///   by key, and whether more matched.
pub trait BlobStore: ObjectStore {
    fn sign(&self, method: SignedFor, key: &ObjectKey, lasts: Duration, now: Timestamp) -> SignedUrl;

    fn list_sized(
        &self,
        prefix: &str,
        most: usize,
    ) -> impl Future<Output = Result<Listed, StoreError>> + Send;
}

/// A shared store: what a fake bucket hands to everyone who opens it.
impl<T: BlobStore + ?Sized> BlobStore for std::sync::Arc<T> {
    fn sign(&self, method: SignedFor, key: &ObjectKey, lasts: Duration, now: Timestamp) -> SignedUrl {
        (**self).sign(method, key, lasts, now)
    }

    fn list_sized(
        &self,
        prefix: &str,
        most: usize,
    ) -> impl Future<Output = Result<Listed, StoreError>> + Send {
        (**self).list_sized(prefix, most)
    }
}

/// When a URL signed at `now` for `lasts` stops working: S3 signs to the second, so the instant is taken down to
/// its second first.
pub const fn signed_until(now: Timestamp, lasts: Duration) -> Timestamp {
    let second = now.as_millis() / 1000 * 1000;
    Timestamp::from_millis(second.saturating_add(lasts.as_secs().saturating_mul(1000)))
}
