use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use weft_domain::ObjectKey;
use weft_ports::{ObjectStore, StoreError, StoreOperation};

/// An object store in memory. `deny` makes it refuse an operation, as a bucket policy missing a
/// permission would.
#[derive(Debug, Default)]
pub struct MemoryStore {
    objects: Mutex<BTreeMap<ObjectKey, Vec<u8>>>,
    denied: Mutex<BTreeSet<Denied>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Denied {
    Put,
    Get,
    Delete,
    List,
}

impl From<StoreOperation> for Denied {
    fn from(operation: StoreOperation) -> Self {
        match operation {
            StoreOperation::Put => Self::Put,
            StoreOperation::Get => Self::Get,
            StoreOperation::Delete => Self::Delete,
            StoreOperation::List => Self::List,
        }
    }
}

impl MemoryStore {
    /// From now on, refuse `operation` with `PermissionDenied`.
    pub fn deny(&self, operation: StoreOperation) {
        lock(&self.denied).insert(operation.into());
    }

    fn check(&self, operation: StoreOperation) -> Result<(), StoreError> {
        if lock(&self.denied).contains(&operation.into()) {
            Err(StoreError::PermissionDenied { operation })
        } else {
            Ok(())
        }
    }
}

impl ObjectStore for MemoryStore {
    async fn put(&self, key: &ObjectKey, bytes: Vec<u8>) -> Result<(), StoreError> {
        self.check(StoreOperation::Put)?;
        lock(&self.objects).insert(key.clone(), bytes);
        Ok(())
    }

    async fn get(&self, key: &ObjectKey) -> Result<Option<Vec<u8>>, StoreError> {
        self.check(StoreOperation::Get)?;
        Ok(lock(&self.objects).get(key).cloned())
    }

    async fn delete(&self, key: &ObjectKey) -> Result<(), StoreError> {
        self.check(StoreOperation::Delete)?;
        lock(&self.objects).remove(key);
        Ok(())
    }

    async fn list(&self, prefix: &str) -> Result<Vec<ObjectKey>, StoreError> {
        self.check(StoreOperation::List)?;
        Ok(lock(&self.objects)
            .keys()
            .filter(|k| k.as_str().starts_with(prefix))
            .cloned()
            .collect())
    }
}

/// A poisoned lock means another test thread panicked; the data is still usable for a fake.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use weft_domain::BucketArea;
    use weft_testkit::block_on;

    use super::*;

    weft_testkit::object_store_contract!((MemoryStore::default(), ()));

    #[test]
    fn refuses_an_operation_it_was_told_to_deny() {
        let store = MemoryStore::default();
        store.deny(StoreOperation::Delete);
        let key = ObjectKey::new(BucketArea::Blobs, "x").unwrap();
        assert_eq!(block_on(store.put(&key, vec![1])), Ok(()));
        assert_eq!(
            block_on(store.delete(&key)),
            Err(StoreError::PermissionDenied {
                operation: StoreOperation::Delete
            })
        );
    }
}
