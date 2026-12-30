use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use weft_domain::ObjectKey;
use weft_ports::{ObjectStore, StoreError, StoreOperation};

use crate::lock;

/// What each read of an object whole waits for before it is answered.
type Wait = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

#[derive(Default)]
struct Waits(Mutex<Option<Wait>>);

impl fmt::Debug for Waits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Waits").field(&lock(&self.0).is_some()).finish()
    }
}

/// An object store in memory. `deny` makes it refuse an operation, as a bucket policy missing a
/// permission would.
#[derive(Debug, Default)]
pub struct MemoryStore {
    pub(crate) objects: Mutex<BTreeMap<ObjectKey, Vec<u8>>>,
    denied: Mutex<BTreeSet<Denied>>,
    /// The operations it never answers.
    silent: Mutex<BTreeSet<Denied>>,
    slow: Waits,
    /// The objects it does not let go of.
    held_on_to: Mutex<BTreeMap<ObjectKey, HeldOnTo>>,
    /// How many deletes it was asked for, whatever it answered.
    deletes: AtomicUsize,
    /// The URLs it signed (decision 0058), by the grant each carries.
    pub(crate) grants: Mutex<crate::blobs::Grants>,
}

/// What a `delete` of an object that stays comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldOnTo {
    /// `PermissionDenied`, as for an object under a retention rule.
    Refused,
    /// No answer.
    Silent,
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

    /// From now on, allow `operation` again.
    pub fn allow(&self, operation: StoreOperation) {
        lock(&self.denied).remove(&operation.into());
    }

    /// From now on, never answer a `delete`, as a server that takes the request and says nothing.
    pub fn never_answers_a_delete(&self) {
        lock(&self.silent).insert(Denied::Delete);
    }

    /// From now on, never answer a read of an object whole, in the same way.
    pub fn never_answers_a_get(&self) {
        lock(&self.silent).insert(Denied::Get);
    }

    /// From now on, answer each read of an object whole only once what `wait` makes for it is over, as a slow bucket does.
    pub fn waits_at_each_get<F>(&self, wait: impl Fn() -> F + Send + Sync + 'static)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        *lock(&self.slow.0) = Some(Arc::new(move || Box::pin(wait())));
    }

    /// From now on, hold on to the object `key` alone, saying so or not.
    pub fn holds_on_to(&self, key: &ObjectKey, how: HeldOnTo) {
        lock(&self.held_on_to).insert(key.clone(), how);
    }

    /// How many times a `delete` was asked for.
    pub fn deletes_asked(&self) -> usize {
        self.deletes.load(Ordering::Relaxed)
    }

    pub(crate) fn check(&self, operation: StoreOperation) -> Result<(), StoreError> {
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

    async fn get_at_most(&self, key: &ObjectKey, most: u64) -> Result<Option<Vec<u8>>, StoreError> {
        self.check(StoreOperation::Get)?;
        if lock(&self.silent).contains(&Denied::Get) {
            std::future::pending::<()>().await;
        }
        let slow = lock(&self.slow.0).clone();
        if let Some(wait) = slow {
            wait().await;
        }
        let found = lock(&self.objects).get(key).cloned();
        match found {
            Some(bytes) if bytes.len() as u64 > most => Err(too_long(most)),
            found => Ok(found),
        }
    }

    async fn delete(&self, key: &ObjectKey) -> Result<(), StoreError> {
        self.deletes.fetch_add(1, Ordering::Relaxed);
        self.check(StoreOperation::Delete)?;
        let held = lock(&self.held_on_to).get(key).copied();
        if held == Some(HeldOnTo::Refused) {
            return Err(StoreError::PermissionDenied { operation: StoreOperation::Delete });
        }
        if held == Some(HeldOnTo::Silent) || lock(&self.silent).contains(&Denied::Delete) {
            std::future::pending::<()>().await;
        }
        lock(&self.objects).remove(key);
        Ok(())
    }

    async fn list(&self, prefix: &str) -> Result<Vec<ObjectKey>, StoreError> {
        self.check(StoreOperation::List)?;
        Ok(lock(&self.objects).keys().filter(|k| k.as_str().starts_with(prefix)).cloned().collect())
    }

    async fn put_file(&self, key: &ObjectKey, from: &Path) -> Result<(), StoreError> {
        self.check(StoreOperation::Put)?;
        let bytes = std::fs::read(from).map_err(|e| unavailable(StoreOperation::Put, &e))?;
        lock(&self.objects).insert(key.clone(), bytes);
        Ok(())
    }

    async fn get_file_at_most(&self, key: &ObjectKey, to: &Path, most: u64) -> Result<bool, StoreError> {
        self.check(StoreOperation::Get)?;
        let Some(bytes) = lock(&self.objects).get(key).cloned() else {
            return Ok(false);
        };
        if bytes.len() as u64 > most {
            return Err(too_long(most));
        }
        let part = to.with_file_name(format!(
            ".{}.part",
            to.file_name().map(|name| name.to_string_lossy()).unwrap_or_default()
        ));
        let written = std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, to));
        written.map_err(|e| unavailable(StoreOperation::Get, &e))?;
        Ok(true)
    }
}

fn too_long(most: u64) -> StoreError {
    StoreError::Unavailable {
        operation: StoreOperation::Get,
        detail: weft_ports::Unread::TooLong(most).to_string(),
    }
}

fn unavailable(operation: StoreOperation, error: &std::io::Error) -> StoreError {
    StoreError::Unavailable { operation, detail: error.to_string() }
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
            Err(StoreError::PermissionDenied { operation: StoreOperation::Delete })
        );
    }
}
