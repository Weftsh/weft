use std::path::Path;

use weft_adapter_fakes::MemoryStore;
use weft_domain::{BucketArea, CommitNote, ConfigKind, DeploySpec, ObjectKey};
use weft_ports::{ObjectStore, StoreOperation};
use weft_testkit::{TempDir, block_on};

use super::{Keeping, again, keep, note};
use crate::archive::Made;

/// `prj_1`'s `rev_1`, built in `data` as a build job leaves it.
fn built(data: &Path) {
    let builds = data.join("builds/prj_1");
    std::fs::create_dir_all(builds.join("rev_1")).unwrap();
    std::fs::write(builds.join("rev_1/server.py"), b"print('hello')").unwrap();
    let spec = DeploySpec::empty(ConfigKind::Procfile);
    std::fs::write(builds.join("rev_1.deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
}

/// What the build in `bucket` says it was made from, unpacked into `dir`.
fn made_in_bucket(bucket: &MemoryStore, dir: &Path) -> Made {
    let key = ObjectKey::new(BucketArea::Images, "prj_1/rev_1.tar.gz").unwrap();
    let bytes = block_on(ObjectStore::get(bucket, &key)).unwrap().unwrap();
    let archive = dir.join("taken.tar.gz");
    std::fs::write(&archive, bytes).unwrap();
    crate::archive::unpack(&archive, &dir.join("taken")).unwrap().made()
}

fn in_bucket(bucket: &MemoryStore) -> bool {
    let key = ObjectKey::new(BucketArea::Images, "prj_1/rev_1.tar.gz").unwrap();
    block_on(ObjectStore::get(bucket, &key)).unwrap().is_some()
}

#[test]
fn a_build_the_bucket_refused_reaches_it_once_the_bucket_takes_it_even_after_a_restart() {
    let (data, bucket) = (TempDir::new("keeping-refused"), MemoryStore::default());
    built(data.path());
    bucket.deny(StoreOperation::Put);
    let made = Made { commit: Some("abc123".to_owned()), note: Some(CommitNote::new("Fix the cart", "Ada")) };
    let refused = keep(Ok(&bucket), data.path(), "prj_1", "rev_1", &made).unwrap_err();
    assert!(refused.contains("sent again each minute"), "{refused}");
    assert!(note(data.path(), "prj_1", "rev_1").is_file(), "noted on disk, so a restart keeps it");
    assert!(again(&bucket, data.path()).is_empty(), "the bucket still refuses");
    bucket.allow(StoreOperation::Put);
    assert_eq!(again(&bucket, data.path()), [("prj_1".to_owned(), "rev_1".to_owned())]);
    assert!(in_bucket(&bucket));
    assert_eq!(made_in_bucket(&bucket, data.path()), made, "what it was made from, kept while it waited");
    assert!(!note(data.path(), "prj_1", "rev_1").exists());
    assert!(again(&bucket, data.path()).is_empty(), "sent once");
}

#[test]
fn a_build_the_bucket_takes_at_once_is_never_noted() {
    let (data, bucket) = (TempDir::new("keeping-taken"), MemoryStore::default());
    built(data.path());
    keep(Ok(&bucket), data.path(), "prj_1", "rev_1", &Made::default()).unwrap();
    assert!(in_bucket(&bucket));
    assert!(!data.path().join("keeping").exists());
}

#[test]
fn a_waiting_build_no_longer_on_the_server_is_forgotten() {
    let (data, bucket) = (TempDir::new("keeping-gone"), MemoryStore::default());
    built(data.path());
    bucket.deny(StoreOperation::Put);
    keep(Ok(&bucket), data.path(), "prj_1", "rev_1", &Made::default()).unwrap_err();
    std::fs::remove_dir_all(data.path().join("builds/prj_1/rev_1")).unwrap();
    bucket.allow(StoreOperation::Put);
    assert!(again(&bucket, data.path()).is_empty());
    assert!(!in_bucket(&bucket));
    assert!(!note(data.path(), "prj_1", "rev_1").exists());
}

#[test]
fn a_build_made_while_the_control_plane_could_not_name_the_bucket_waits_for_it() {
    let (data, bucket) = (TempDir::new("keeping-unnamed"), MemoryStore::default());
    built(data.path());
    let refused = keep(
        Err("the control plane could not say which".to_owned()),
        data.path(),
        "prj_1",
        "rev_1",
        &Made::default(),
    );
    assert!(refused.unwrap_err().starts_with("the control plane could not say which"));
    assert_eq!(again(&bucket, data.path()), [("prj_1".to_owned(), "rev_1".to_owned())]);
    assert!(in_bucket(&bucket));
}

#[test]
fn nothing_is_packed_again_while_the_bucket_cannot_be_asked() {
    let (data, bucket) = (TempDir::new("keeping-away"), MemoryStore::default());
    built(data.path());
    bucket.deny(StoreOperation::Put);
    keep(Ok(&bucket), data.path(), "prj_1", "rev_1", &Made::default()).unwrap_err();
    bucket.deny(StoreOperation::List);
    bucket.allow(StoreOperation::Put);
    assert!(again(&bucket, data.path()).is_empty());
    assert!(!in_bucket(&bucket), "not sent while the bucket cannot say what it holds");
    assert!(note(data.path(), "prj_1", "rev_1").is_file());
}

#[test]
fn a_waiting_build_the_bucket_already_holds_is_not_sent_again() {
    let (data, bucket) = (TempDir::new("keeping-there"), MemoryStore::default());
    built(data.path());
    bucket.deny(StoreOperation::Put);
    keep(Ok(&bucket), data.path(), "prj_1", "rev_1", &Made::default()).unwrap_err();
    bucket.allow(StoreOperation::Put);
    let key = ObjectKey::new(BucketArea::Images, "prj_1/rev_1.tar.gz").unwrap();
    block_on(ObjectStore::put(&bucket, &key, b"kept by another server".to_vec())).unwrap();
    assert!(again(&bucket, data.path()).is_empty());
    assert_eq!(block_on(ObjectStore::get(&bucket, &key)).unwrap().unwrap(), b"kept by another server");
    assert!(!note(data.path(), "prj_1", "rev_1").exists());
}

#[test]
fn waiting_builds_are_sent_again_once_a_minute() {
    let keeping = Keeping::default();
    assert!(keeping.due(1_000));
    assert!(!keeping.due(60_999));
    assert!(keeping.due(61_000));
}
