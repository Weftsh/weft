//! The `ObjectStore` contract. Every adapter runs it with `object_store_contract!`:
//!
//! ```ignore
//! weft_testkit::object_store_contract!((MemoryStore::default(), ()));
//! ```
//!
//! The expression yields `(store, guard)`; the guard (a `TempDir`, say) lives until the case ends.

use weft_domain::{BucketArea, ObjectKey};
use weft_ports::ObjectStore;

fn key(area: BucketArea, path: &str) -> ObjectKey {
    ObjectKey::new(area, path).unwrap()
}

pub async fn returns_what_was_put(store: &impl ObjectStore) {
    let k = key(BucketArea::Blobs, "team_1/report.pdf");
    store.put(&k, b"hello".to_vec()).await.unwrap();
    assert_eq!(store.get(&k).await.unwrap(), Some(b"hello".to_vec()));
}

pub async fn reads_a_missing_key_as_none(store: &impl ObjectStore) {
    assert_eq!(store.get(&key(BucketArea::Snapshots, "nope")).await.unwrap(), None);
}

pub async fn replaces_an_object_on_a_second_put(store: &impl ObjectStore) {
    let k = key(BucketArea::Cache, "deps.tar");
    store.put(&k, b"old".to_vec()).await.unwrap();
    store.put(&k, b"new".to_vec()).await.unwrap();
    assert_eq!(store.get(&k).await.unwrap(), Some(b"new".to_vec()));
    assert_eq!(store.list("cache/").await.unwrap(), vec![k]);
}

pub async fn deletes_and_treats_a_missing_delete_as_done(store: &impl ObjectStore) {
    let k = key(BucketArea::Images, "rev_1.oci");
    store.put(&k, b"image".to_vec()).await.unwrap();
    store.delete(&k).await.unwrap();
    assert_eq!(store.get(&k).await.unwrap(), None);
    store.delete(&k).await.unwrap();
}

pub async fn lists_keys_under_a_prefix_in_order(store: &impl ObjectStore) {
    let keys = ["blobs/b/2", "blobs/a/1", "blobs/ab", "assets/a/1", "blobs/c"];
    for k in keys {
        store.put(&ObjectKey::parse(k).unwrap(), k.as_bytes().to_vec()).await.unwrap();
    }
    let listed: Vec<String> = store.list("blobs/a").await.unwrap().iter().map(ToString::to_string).collect();
    assert_eq!(listed, ["blobs/a/1", "blobs/ab"]);
    assert_eq!(store.list("blobs/").await.unwrap().len(), 4);
    assert_eq!(store.list("isr/").await.unwrap(), Vec::<ObjectKey>::new());
}

pub async fn keeps_a_key_and_keys_beneath_it_apart(store: &impl ObjectStore) {
    let parent = key(BucketArea::Blobs, "a");
    let child = key(BucketArea::Blobs, "a/b");
    store.put(&parent, b"parent".to_vec()).await.unwrap();
    store.put(&child, b"child".to_vec()).await.unwrap();
    assert_eq!(store.get(&parent).await.unwrap(), Some(b"parent".to_vec()));
    assert_eq!(store.get(&child).await.unwrap(), Some(b"child".to_vec()));
    assert_eq!(store.list("blobs/").await.unwrap(), vec![parent, child]);
}

pub async fn round_trips_empty_and_large_objects(store: &impl ObjectStore) {
    let empty = key(BucketArea::Isr, "empty");
    let large = key(BucketArea::Snapshots, "app/big.ckpt");
    let bytes: Vec<u8> = (0..1_048_576u32).map(|i| (i % 251) as u8).collect();
    store.put(&empty, Vec::new()).await.unwrap();
    store.put(&large, bytes.clone()).await.unwrap();
    assert_eq!(store.get(&empty).await.unwrap(), Some(Vec::new()));
    assert_eq!(store.get(&large).await.unwrap(), Some(bytes));
}

pub async fn refuses_to_hold_an_object_larger_than_the_most_it_was_given(store: &impl ObjectStore) {
    let k = key(BucketArea::Cache, "probe");
    store.put(&k, b"exactly".to_vec()).await.unwrap();
    assert_eq!(store.get_at_most(&k, 7).await.unwrap(), Some(b"exactly".to_vec()));
    let refused = store.get_at_most(&k, 6).await;
    assert!(
        matches!(
            &refused,
            Err(weft_ports::StoreError::Unavailable { operation: weft_ports::StoreOperation::Get, .. })
        ),
        "{refused:?}"
    );
    assert!(refused.unwrap_err().is_too_long(6), "the store answered: what it holds is not what may be held");
}

/// A file of `len` bytes that are not all the same, in `dir`.
fn file_of(dir: &std::path::Path, name: &str, len: u32) -> (std::path::PathBuf, Vec<u8>) {
    let bytes: Vec<u8> = (0..len).map(|i| (i % 253) as u8).collect();
    let path = dir.join(name);
    std::fs::write(&path, &bytes).unwrap();
    (path, bytes)
}

pub async fn streams_a_file_in_and_out(store: &impl ObjectStore) {
    let dir = crate::TempDir::new("object-store-files");
    let (from, bytes) = file_of(dir.path(), "build.tar.gz", 3 * 1_048_576 + 17);
    let k = key(BucketArea::Images, "proj_1/rev_1.tar.gz");
    store.put_file(&k, &from).await.unwrap();
    assert_eq!(store.get(&k).await.unwrap().as_deref(), Some(bytes.as_slice()));
    let to = dir.path().join("fetched.tar.gz");
    assert!(store.get_file_at_most(&k, &to, bytes.len() as u64).await.unwrap());
    assert_eq!(std::fs::read(&to).unwrap(), bytes);
    assert_eq!(store.list("images/").await.unwrap(), vec![k]);
}

pub async fn fetches_nothing_into_a_file_for_a_missing_key(store: &impl ObjectStore) {
    let dir = crate::TempDir::new("object-store-files");
    let to = dir.path().join("nothing");
    assert!(!store.get_file_at_most(&key(BucketArea::Images, "proj_1/rev_9.tar.gz"), &to, 1).await.unwrap());
    assert!(!to.exists());
}

pub async fn refuses_to_fetch_an_object_larger_than_the_most_it_was_given(store: &impl ObjectStore) {
    let dir = crate::TempDir::new("object-store-files");
    let (k, to) = (key(BucketArea::Images, "proj_1/rev_3.tar.gz"), dir.path().join("fetched"));
    store.put(&k, b"exactly".to_vec()).await.unwrap();
    let refused = store.get_file_at_most(&k, &to, 6).await.unwrap_err();
    assert!(refused.is_too_long(6), "the store answered: what it holds is not what may be held: {refused:?}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "something of it is left");
    assert!(store.get_file_at_most(&k, &to, 7).await.unwrap());
    assert_eq!(std::fs::read(&to).unwrap(), b"exactly");
}

pub async fn replaces_what_was_put_with_a_file_and_a_file_with_bytes(store: &impl ObjectStore) {
    let dir = crate::TempDir::new("object-store-files");
    let (from, bytes) = file_of(dir.path(), "new", 1000);
    let k = key(BucketArea::Cache, "deps.tar");
    store.put(&k, b"old".to_vec()).await.unwrap();
    store.put_file(&k, &from).await.unwrap();
    assert_eq!(store.get(&k).await.unwrap(), Some(bytes));
    store.put(&k, b"newer".to_vec()).await.unwrap();
    let to = dir.path().join("fetched");
    std::fs::write(&to, b"what was here before").unwrap();
    assert!(store.get_file_at_most(&k, &to, 5).await.unwrap());
    assert_eq!(std::fs::read(&to).unwrap(), b"newer");
}

pub async fn refuses_to_put_a_file_that_is_not_there(store: &impl ObjectStore) {
    let dir = crate::TempDir::new("object-store-files");
    let k = key(BucketArea::Images, "proj_1/rev_2.tar.gz");
    assert!(matches!(
        store.put_file(&k, &dir.path().join("missing")).await,
        Err(weft_ports::StoreError::Unavailable { operation: weft_ports::StoreOperation::Put, .. })
    ));
    assert_eq!(store.get(&k).await.unwrap(), None);
}

/// One `#[test]` per contract case, each on a fresh store.
#[macro_export]
macro_rules! object_store_contract {
    (async $make:expr, $run:path) => {
        mod object_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(object_store; async $make, $run; returns_what_was_put,
                reads_a_missing_key_as_none,
                replaces_an_object_on_a_second_put,
                deletes_and_treats_a_missing_delete_as_done,
                lists_keys_under_a_prefix_in_order,
                keeps_a_key_and_keys_beneath_it_apart,
                round_trips_empty_and_large_objects,
                refuses_to_hold_an_object_larger_than_the_most_it_was_given,
                streams_a_file_in_and_out,
                fetches_nothing_into_a_file_for_a_missing_key,
                refuses_to_fetch_an_object_larger_than_the_most_it_was_given,
                replaces_what_was_put_with_a_file_and_a_file_with_bytes,
                refuses_to_put_a_file_that_is_not_there);
        }
    };
    ($make:expr) => {
        mod object_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(object_store; sync $make; returns_what_was_put,
                reads_a_missing_key_as_none,
                replaces_an_object_on_a_second_put,
                deletes_and_treats_a_missing_delete_as_done,
                lists_keys_under_a_prefix_in_order,
                keeps_a_key_and_keys_beneath_it_apart,
                round_trips_empty_and_large_objects,
                refuses_to_hold_an_object_larger_than_the_most_it_was_given,
                streams_a_file_in_and_out,
                fetches_nothing_into_a_file_for_a_missing_key,
                refuses_to_fetch_an_object_larger_than_the_most_it_was_given,
                replaces_what_was_put_with_a_file_and_a_file_with_bytes,
                refuses_to_put_a_file_that_is_not_there);
        }
    };
}
