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
                round_trips_empty_and_large_objects);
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
                round_trips_empty_and_large_objects);
        }
    };
}
