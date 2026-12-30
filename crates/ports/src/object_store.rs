//! Object storage: the customer's S3-compatible bucket, or local disk when none is connected.

use std::fmt;
use std::future::Future;
use std::path::Path;

use weft_domain::ObjectKey;

/// Which operation a store refused, so a failed credential check can name the missing permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreOperation {
    Put,
    Get,
    Delete,
    List,
}

impl StoreOperation {
    pub const ALL: [Self; 4] = [Self::Put, Self::Get, Self::Delete, Self::List];
}

impl fmt::Display for StoreOperation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Put => "write",
            Self::Get => "read",
            Self::Delete => "delete",
            Self::List => "list",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    #[error("the store refused to {operation}: the credentials lack that permission")]
    PermissionDenied { operation: StoreOperation },
    #[error("the store could not {operation}: {detail}")]
    Unavailable { operation: StoreOperation, detail: String },
}

impl StoreError {
    /// Whether a `get_at_most` or `get_file_at_most` of `most` bytes was refused for an object larger than that: the store
    /// answered, and what it holds there is not what whoever asked may hold.
    pub fn is_too_long(&self, most: u64) -> bool {
        let too_long = crate::Unread::TooLong(most).to_string();
        matches!(self, Self::Unavailable { operation: StoreOperation::Get, detail } if *detail == too_long)
    }
}

/// The most an object read whole into memory may be: twice the largest an agent keeps to read back so (a page or an
/// image an app cached, 32 MB). Anything larger moves by `put_file` and `get_file_at_most`.
pub const MOST_HELD: u64 = 64 * 1024 * 1024;

/// Durable objects under validated keys.
///
/// - `put` returns only once the object is durable, and replaces any object under the same key.
/// - `get_at_most` reads an object whole into memory, and is `Unavailable` when the store sends more than `most` bytes for
///   it: a bucket is a place its team named, and what answers there may send without end. `get` is that with
///   [`MOST_HELD`], more than any object Weft reads whole.
/// - `get` of a missing key is `Ok(None)`; `delete` of a missing key is `Ok(())`.
/// - `list` returns every key that starts with `prefix` (string prefix, as S3 does), sorted; a store whose listing does
///   not end is `Unavailable`, never waited on for ever.
/// - `put_file` and `get_file_at_most` move an object to and from a local file without holding it in memory (a build, a
///   snapshot): `put_file` is `put` of the file's bytes; `get_file_at_most` leaves the whole object at `to`, or nothing
///   there when it fails, and is `Ok(false)` for a missing key. It writes no more than one byte past `most`, and is
///   `Unavailable` for an object larger than that: how large one is, whoever may write to the bucket decides.
pub trait ObjectStore: Send + Sync {
    fn put(&self, key: &ObjectKey, bytes: Vec<u8>) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn get_at_most(
        &self,
        key: &ObjectKey,
        most: u64,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, StoreError>> + Send;

    fn get(&self, key: &ObjectKey) -> impl Future<Output = Result<Option<Vec<u8>>, StoreError>> + Send {
        self.get_at_most(key, MOST_HELD)
    }

    fn delete(&self, key: &ObjectKey) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn list(&self, prefix: &str) -> impl Future<Output = Result<Vec<ObjectKey>, StoreError>> + Send;

    fn put_file(&self, key: &ObjectKey, from: &Path) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn get_file_at_most(
        &self,
        key: &ObjectKey,
        to: &Path,
        most: u64,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

/// A shared store: what a fake bucket hands to everyone who opens it.
impl<T: ObjectStore + ?Sized> ObjectStore for std::sync::Arc<T> {
    fn put(&self, key: &ObjectKey, bytes: Vec<u8>) -> impl Future<Output = Result<(), StoreError>> + Send {
        (**self).put(key, bytes)
    }

    fn get_at_most(
        &self,
        key: &ObjectKey,
        most: u64,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, StoreError>> + Send {
        (**self).get_at_most(key, most)
    }

    fn delete(&self, key: &ObjectKey) -> impl Future<Output = Result<(), StoreError>> + Send {
        (**self).delete(key)
    }

    fn list(&self, prefix: &str) -> impl Future<Output = Result<Vec<ObjectKey>, StoreError>> + Send {
        (**self).list(prefix)
    }

    fn put_file(&self, key: &ObjectKey, from: &Path) -> impl Future<Output = Result<(), StoreError>> + Send {
        (**self).put_file(key, from)
    }

    fn get_file_at_most(
        &self,
        key: &ObjectKey,
        to: &Path,
        most: u64,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send {
        (**self).get_file_at_most(key, to, most)
    }
}
