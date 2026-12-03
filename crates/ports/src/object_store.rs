//! Object storage: the customer's S3-compatible bucket, or local disk when none is connected.

use std::fmt;
use std::future::Future;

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

/// Durable objects under validated keys.
///
/// - `put` returns only once the object is durable, and replaces any object under the same key.
/// - `get` of a missing key is `Ok(None)`; `delete` of a missing key is `Ok(())`.
/// - `list` returns every key that starts with `prefix` (string prefix, as S3 does), sorted.
pub trait ObjectStore: Send + Sync {
    fn put(&self, key: &ObjectKey, bytes: Vec<u8>) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn get(&self, key: &ObjectKey) -> impl Future<Output = Result<Option<Vec<u8>>, StoreError>> + Send;

    fn delete(&self, key: &ObjectKey) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn list(&self, prefix: &str) -> impl Future<Output = Result<Vec<ObjectKey>, StoreError>> + Send;
}

/// A shared store: what a fake bucket hands to everyone who opens it.
impl<T: ObjectStore + ?Sized> ObjectStore for std::sync::Arc<T> {
    fn put(&self, key: &ObjectKey, bytes: Vec<u8>) -> impl Future<Output = Result<(), StoreError>> + Send {
        (**self).put(key, bytes)
    }

    fn get(&self, key: &ObjectKey) -> impl Future<Output = Result<Option<Vec<u8>>, StoreError>> + Send {
        (**self).get(key)
    }

    fn delete(&self, key: &ObjectKey) -> impl Future<Output = Result<(), StoreError>> + Send {
        (**self).delete(key)
    }

    fn list(&self, prefix: &str) -> impl Future<Output = Result<Vec<ObjectKey>, StoreError>> + Send {
        (**self).list(prefix)
    }
}
