//! A bucket lets go of a connection nothing was asked on for a while, and may do so just as the next call arrives: a
//! build, a deploy or a backup then fails with "Connection reset by peer", and nobody knows whether a file was kept.

use std::net::IpAddr;

use weft_domain::{BucketArea, ObjectKey};
use weft_ports::{ObjectStore, StoreError, StoreOperation};
use weft_testkit::TempDir;
use weft_testkit::closing::Closing;

use super::{S3Location, S3Store};
use crate::stand_in::{KEY, SECRET, run};

fn store(bucket: &Closing) -> S3Store {
    let location = S3Location {
        endpoint: bucket.url.clone(),
        region: "us-east-1".to_owned(),
        bucket: "weft".to_owned(),
    };
    S3Store::new(&location, KEY, SECRET, "").unwrap()
}

fn key() -> ObjectKey {
    ObjectKey::new(BucketArea::Blobs, "x").unwrap()
}

/// Every kind of call, each after the bucket let go of the connection of the one before.
async fn asks(store: S3Store, bucket: &Closing, holds: &str) {
    let folder = TempDir::new("s3-closing");
    let file = folder.path().join("file");
    store.put(&key(), b"kept".to_vec()).await.expect("the put");
    assert_eq!(store.get(&key()).await.expect("the get"), Some(holds.into()));
    std::fs::write(&file, "kept").unwrap();
    store.put_file(&key(), &file).await.expect("the file's put");
    assert!(store.get_file_at_most(&key(), &file, 4).await.expect("the file's get"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), holds);
    store.delete(&key()).await.expect("the delete");
    let arrived: Vec<_> =
        bucket.arrived().iter().map(|call| call.split('?').next().unwrap().to_owned()).collect();
    assert_eq!(
        arrived,
        [
            "PUT /weft/blobs/x",
            "GET /weft/blobs/x",
            "PUT /weft/blobs/x",
            "GET /weft/blobs/x",
            "DELETE /weft/blobs/x"
        ]
    );
}

#[test]
fn asks_on_no_connection_the_bucket_may_be_closing() {
    run(async {
        // An empty answer too, as a bucket gives a put: a client may keep the connection of either.
        for holds in ["", "held"] {
            let bucket = Closing::after(1, holds);
            asks(store(&bucket), &bucket, holds).await;
        }
    });
}

#[test]
fn a_store_held_to_some_addresses_asks_on_none_either() {
    run(async {
        for holds in ["", "held"] {
            let bucket = Closing::after(1, holds);
            asks(store(&bucket).only_to(|ip: IpAddr| ip.is_loopback()), &bucket, holds).await;
        }
    });
}

/// A call that was lost may have been done: made again by itself, a delete could take what was put there since.
#[test]
fn a_call_lost_on_the_way_is_not_sent_again() {
    run(async {
        let bucket = Closing::after(0, "");
        let store = store(&bucket);
        let put = store.put(&key(), b"kept".to_vec()).await;
        assert!(
            matches!(put, Err(StoreError::Unavailable { operation: StoreOperation::Put, .. })),
            "{put:?}"
        );
        let deleted = store.delete(&key()).await;
        assert!(
            matches!(deleted, Err(StoreError::Unavailable { operation: StoreOperation::Delete, .. })),
            "{deleted:?}"
        );
        let arrived = bucket.arrived();
        let puts = arrived.iter().filter(|call| call.starts_with("PUT /weft/blobs/x?")).count();
        assert_eq!((arrived.len(), puts), (2, 1), "each call arrived once: {arrived:?}");
    });
}
