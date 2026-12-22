//! Saving storage credentials runs a write, read and delete test, and a failure says exactly which
//! permission is missing (PRD, "Bring your own S3").

use weft_domain::{BucketArea, ObjectKey};
use weft_ports::{Clock, ObjectStore, StoreError, StoreOperation};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StorageCheckError {
    #[error("the credentials cannot {0} objects: add that permission to the bucket policy and save again")]
    MissingPermission(StoreOperation),
    #[error(
        "the bucket answered, but returned different bytes than were written: check for a proxy or a lifecycle rule rewriting objects"
    )]
    ReadBackMismatch,
    #[error("the bucket could not be reached: {0}")]
    Unreachable(String),
}

impl From<StoreError> for StorageCheckError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::PermissionDenied { operation } => Self::MissingPermission(operation),
            StoreError::Unavailable { detail, .. } => Self::Unreachable(detail),
        }
    }
}

/// The most read back of the probe: room to see that something rewrote it, and no more.
const MOST_READ_BACK: u64 = 4 * 1024;

/// Writes a probe object, reads it back and deletes it. Leaves nothing behind on success.
pub async fn check_storage(
    store: &impl ObjectStore,
    clock: &(impl Clock + ?Sized),
) -> Result<(), StorageCheckError> {
    let probe = probe_key(clock)?;
    let body = format!("weft storage check {}", clock.now().as_millis()).into_bytes();
    store.put(&probe, body.clone()).await?;
    // Delete even when the read fails, so a check that names a missing read permission leaves no probe.
    // Whoever asked named the place, so what it sends back is read no further than a probe could need.
    let read = store.get_at_most(&probe, MOST_READ_BACK).await;
    let deleted = store.delete(&probe).await;
    let read = read?;
    deleted?;
    if read.as_deref() != Some(body.as_slice()) {
        return Err(StorageCheckError::ReadBackMismatch);
    }
    Ok(())
}

fn probe_key(clock: &(impl Clock + ?Sized)) -> Result<ObjectKey, StorageCheckError> {
    ObjectKey::new(BucketArea::Cache, &format!("weft-probe-{}", clock.now().as_millis()))
        .map_err(|error| StorageCheckError::Unreachable(error.to_string()))
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::{ManualClock, MemoryStore};
    use weft_testkit::block_on;

    use super::*;

    #[test]
    fn passes_and_leaves_nothing_behind_when_every_permission_is_there() {
        let (store, clock) = (MemoryStore::default(), ManualClock::at(42));
        assert_eq!(block_on(check_storage(&store, &clock)), Ok(()));
        assert_eq!(block_on(store.list("")), Ok(vec![]));
    }

    #[test]
    fn names_the_permission_that_is_missing() {
        for operation in [StoreOperation::Put, StoreOperation::Get, StoreOperation::Delete] {
            let (store, clock) = (MemoryStore::default(), ManualClock::at(42));
            store.deny(operation);
            assert_eq!(
                block_on(check_storage(&store, &clock)),
                Err(StorageCheckError::MissingPermission(operation)),
                "{operation}"
            );
        }
    }

    #[test]
    fn cleans_up_the_probe_even_when_reading_is_refused() {
        let (store, clock) = (MemoryStore::default(), ManualClock::at(42));
        store.deny(StoreOperation::Get);
        assert!(block_on(check_storage(&store, &clock)).is_err());
        assert_eq!(block_on(store.list("")), Ok(vec![]));
    }

    #[test]
    fn explains_the_missing_permission_in_words_a_person_can_act_on() {
        let message = StorageCheckError::MissingPermission(StoreOperation::Delete).to_string();
        assert_eq!(
            message,
            "the credentials cannot delete objects: add that permission to the bucket policy and save again"
        );
    }
}
