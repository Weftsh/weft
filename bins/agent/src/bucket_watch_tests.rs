use std::sync::Arc;

use weft_adapter_fakes::MemoryStore;
use weft_contracts::AgentBucket;
use weft_domain::{BucketArea, ObjectKey};
use weft_ports::{StoreError, StoreOperation};

use super::*;

fn watched() -> (Arc<MemoryStore>, Arc<BucketWatch>, Watched) {
    let (store, watch) = (Arc::new(MemoryStore::default()), Arc::new(BucketWatch::default()));
    let shelf = Arc::clone(&store) as Arc<dyn Shelf>;
    (store, Arc::clone(&watch), Watched { shelf, watch })
}

fn a_key() -> ObjectKey {
    ObjectKey::new(BucketArea::Images, "shop/r1.tar.gz").unwrap()
}

#[test]
fn a_refused_write_marks_the_bucket_away_until_a_write_is_answered() {
    let (store, watch, bucket) = watched();
    assert_eq!(watch.away(), None, "nothing was asked of it yet");
    store.deny(StoreOperation::Put);
    assert!(bucket.put(&a_key(), b"built".to_vec()).is_err());
    let why = watch.away().expect("a refused write leaves it away");
    assert!(why.contains("refused to write"), "{why}");
    store.allow(StoreOperation::Put);
    bucket.put(&a_key(), b"built".to_vec()).unwrap();
    assert_eq!(watch.away(), None, "the write was answered");
}

#[test]
fn a_read_answered_says_nothing_of_writes() {
    let (store, watch, bucket) = watched();
    store.deny(StoreOperation::Put);
    assert!(bucket.put(&a_key(), b"built".to_vec()).is_err());
    assert_eq!(bucket.get(&a_key(), 100).unwrap(), Held::Nothing, "a key not there is an answer");
    assert!(bucket.list("images/").is_ok());
    assert!(watch.away().is_some(), "writes are still refused");
}

/// Whoever may write to the bucket may put something larger there: that says nothing of whether it can be read.
#[test]
fn an_object_larger_than_was_asked_for_is_an_answer_and_ends_a_refusal() {
    let (store, watch, bucket) = watched();
    let dir = weft_testkit::TempDir::new("bucket-watch-larger");
    let to = dir.path().join("fetched");
    bucket.put(&a_key(), b"built".to_vec()).unwrap();
    store.deny(StoreOperation::Get);
    assert!(bucket.get_file(&a_key(), &to, 4).is_err());
    assert!(watch.away().is_some());
    store.allow(StoreOperation::Get);
    assert_eq!(bucket.get_file(&a_key(), &to, 4).unwrap(), Held::Larger);
    assert_eq!(watch.away(), None, "the read was answered");
    assert_eq!(bucket.get(&a_key(), 4).unwrap(), Held::Larger);
    assert_eq!(watch.away(), None);
}

#[test]
fn says_each_reason_once_and_every_kind_refused() {
    let watch = BucketWatch::default();
    let down = || Err::<(), _>("the store could not be reached: connection refused".to_owned());
    let _ = watch.saw(Kind::Write, down());
    let _ = watch.saw(Kind::Read, down());
    assert_eq!(watch.away().as_deref(), Some("the store could not be reached: connection refused"));
    let _ = watch.saw(Kind::Delete, Err::<(), _>("the store refused to delete".to_owned()));
    let why = watch.away().unwrap();
    assert_eq!(why, "the store could not be reached: connection refused; the store refused to delete");
}

#[test]
fn says_one_cause_once_with_every_call_it_stopped() {
    let watch = BucketWatch::default();
    let down = |operation| StoreError::Unavailable { operation, detail: "io: Connection refused".to_owned() };
    let _ = watch.saw(Kind::List, Err::<(), _>(down(StoreOperation::List).to_string()));
    let _ = watch.saw(Kind::Write, Err::<(), _>(down(StoreOperation::Put).to_string()));
    let _ = watch.saw(Kind::Read, Err::<(), _>(down(StoreOperation::Get).to_string()));
    let refused = StoreError::PermissionDenied { operation: StoreOperation::Delete };
    let _ = watch.saw(Kind::Delete, Err::<(), _>(refused.to_string()));
    assert_eq!(
        watch.away().unwrap(),
        "the store could not write, read or list: io: Connection refused; \
         the store refused to delete: the credentials lack that permission"
    );
    let _ = watch.saw(Kind::Delete, Err::<(), _>(down(StoreOperation::Delete).to_string()));
    assert_eq!(
        watch.away().unwrap(),
        "the store could not write, read, delete or list: io: Connection refused"
    );
    let _ = watch.saw(Kind::Read, Ok(()));
    let _ = watch.saw(Kind::List, Ok(()));
    assert_eq!(watch.away().unwrap(), "the store could not write or delete: io: Connection refused");
}

#[test]
fn tries_again_once_a_minute_and_only_while_away() {
    let watch = BucketWatch::default();
    watch.names(Some(&bucket("acme-weft", "AKIAACME")));
    assert!(!watch.probe_due(0), "a bucket that answers is not tried");
    let _ = watch.saw(Kind::List, Err::<(), _>("the store refused to list".to_owned()));
    assert!(watch.probe_due(1_000));
    assert!(!watch.probe_due(30_000), "not twice in a minute");
    assert!(watch.probe_due(61_000));
    watch.names(None);
    assert!(!watch.probe_due(200_000), "the team has disconnected its bucket");
    assert_eq!(watch.away(), None);
}

fn bucket(name: &str, key: &str) -> AgentBucket {
    AgentBucket {
        endpoint: "https://s3.eu-central-1.amazonaws.com".to_owned(),
        region: "eu-central-1".to_owned(),
        bucket: name.to_owned(),
        prefix: "weft".to_owned(),
        access_key_id: key.to_owned(),
        secret_access_key: "s3cr3t".to_owned(),
    }
}

#[test]
fn another_bucket_or_key_is_watched_afresh() {
    let watch = BucketWatch::default();
    watch.names(Some(&bucket("acme-weft", "AKIAOLD")));
    let _ = watch.saw(Kind::Write, Err::<(), _>("the store refused to write".to_owned()));
    watch.names(Some(&bucket("acme-weft", "AKIAOLD")));
    assert!(watch.away().is_some(), "the same bucket is still away");
    watch.names(Some(&bucket("acme-weft", "AKIANEW")));
    assert_eq!(watch.away(), None, "a new key says nothing of what the old one was refused");
    let _ = watch.saw(Kind::Write, Err::<(), _>("the store refused to write".to_owned()));
    watch.names(Some(&bucket("acme-other", "AKIANEW")));
    assert_eq!(watch.away(), None, "nor does another bucket");
}

#[test]
fn the_probe_tries_every_kind_and_leaves_nothing_behind() {
    let (store, watch, bucket) = watched();
    for operation in StoreOperation::ALL {
        store.deny(operation);
    }
    probe(&bucket, "srv_1");
    let refused = |words| format!("the store refused to {words}: the credentials lack that permission");
    assert_eq!(watch.away().unwrap(), refused("write, read, delete or list"));
    store.allow(StoreOperation::Get);
    store.allow(StoreOperation::List);
    probe(&bucket, "srv_1");
    assert_eq!(watch.away().unwrap(), refused("write or delete"));
    for operation in StoreOperation::ALL {
        store.allow(operation);
    }
    probe(&bucket, "srv_1");
    assert_eq!(watch.away(), None, "every kind was answered");
    assert_eq!(bucket.list("").unwrap(), Vec::<ObjectKey>::new(), "the probe was deleted");
}
