use std::sync::Arc;

use weft_adapter_fakes::{ManualClock, MemoryStore};
use weft_domain::{BucketArea, ObjectKey};
use weft_ports::ObjectStore;
use weft_testkit::block_on;

use super::*;

fn project() -> ProjectId {
    ProjectId::parse("prj_shop").unwrap()
}

fn blobs<'a>(store: &Arc<MemoryStore>, clock: &'a ManualClock) -> Blobs<'a, Arc<MemoryStore>, ManualClock> {
    Blobs { bucket: Arc::clone(store), project: project(), clock }
}

#[test]
fn signs_an_upload_for_fifteen_minutes_and_a_download_for_an_hour_unless_asked() {
    let (store, clock) = (Arc::new(MemoryStore::default()), ManualClock::at(1_000_000));
    let blobs = blobs(&store, &clock);
    let (path, put) = blobs.upload("avatars/ada.png").unwrap();
    assert_eq!(path.as_str(), "avatars/ada.png");
    assert!(put.url.contains("/blobs/prj_shop/avatars/ada.png?"), "{}", put.url);
    assert_eq!(put.expires_at.as_millis(), 1_000_000 + 15 * 60 * 1000);
    let (_, get) = blobs.url("avatars/ada.png", None).unwrap();
    assert_eq!(get.expires_at.as_millis(), 1_000_000 + 3_600_000);
    let (_, short) = blobs.url("avatars/ada.png", Some("60")).unwrap();
    assert_eq!(short.expires_at.as_millis(), 1_060_000);
    // What the PUT URL stores, the GET URL returns.
    assert_eq!(store.answer("PUT", &put.url, b"ada".to_vec(), clock.now()).0, 200);
    assert_eq!(store.answer("GET", &get.url, Vec::new(), clock.now()), (200, b"ada".to_vec()));
}

#[test]
fn refuses_a_path_that_climbs_out_and_a_url_that_lasts_too_long() {
    let (store, clock) = (Arc::new(MemoryStore::default()), ManualClock::at(0));
    let blobs = blobs(&store, &clock);
    assert!(matches!(blobs.upload("../other/x"), Err(BlobsError::Invalid(BlobError::BadPart(_)))));
    assert_eq!(blobs.url("a.txt", Some("604801")).unwrap_err(), BlobsError::Invalid(BlobError::Lasts));
    assert_eq!(blobs.url("a.txt", Some("soon")).unwrap_err(), BlobsError::Invalid(BlobError::Lasts));
    assert!(matches!(block_on(blobs.list("../")), Err(BlobsError::Invalid(BlobError::BadPrefix))));
}

#[test]
fn lists_and_removes_only_its_own_projects_files() {
    let (store, clock) = (Arc::new(MemoryStore::default()), ManualClock::at(0));
    for key in
        ["blobs/prj_shop/avatars/ada.png", "blobs/prj_shop/exports/2026.csv", "blobs/prj_shopper/a.txt"]
    {
        block_on(store.put(&ObjectKey::parse(key).unwrap(), b"1234".to_vec())).unwrap();
    }
    let cache = ObjectKey::new(BucketArea::Cache, "prj_shop/deps.tar").unwrap();
    block_on(store.put(&cache, Vec::new())).unwrap();
    let blobs = blobs(&store, &clock);
    let all = block_on(blobs.list("")).unwrap();
    let paths: Vec<&str> = all.blobs.iter().map(|b| b.path.as_str()).collect();
    assert_eq!(paths, ["avatars/ada.png", "exports/2026.csv"]);
    assert!(all.blobs.iter().all(|b| b.size == 4));
    let avatars = block_on(blobs.list("avatars/")).unwrap();
    assert_eq!(avatars.blobs.len(), 1);
    assert_eq!(block_on(blobs.delete("avatars/ada.png")).unwrap().as_str(), "avatars/ada.png");
    assert_eq!(block_on(blobs.list("")).unwrap().blobs.len(), 1);
    assert_eq!(
        block_on(blobs.delete("avatars/ada.png")).unwrap().as_str(),
        "avatars/ada.png",
        "twice is done too"
    );
    let other = ObjectKey::parse("blobs/prj_shopper/a.txt").unwrap();
    assert_eq!(block_on(store.get(&other)).unwrap(), Some(b"1234".to_vec()));
}

#[test]
fn says_which_permission_a_bucket_refuses() {
    let (store, clock) = (Arc::new(MemoryStore::default()), ManualClock::at(0));
    store.deny(weft_ports::StoreOperation::List);
    let refused = block_on(blobs(&store, &clock).list("")).unwrap_err();
    assert!(refused.to_string().contains("refused to list"), "{refused}");
}
