//! Whose word a store takes for its bucket's certificate (decision 2226): Mozilla's authorities', and where those refuse
//! it, those of the `Trust` it was told to go by, unless it is held to some addresses.

use weft_domain::{BucketArea, ObjectKey};
use weft_ports::{ObjectStore, StoreError};
use weft_reach::Trust;
use weft_testkit::TempDir;
use weft_testkit::own_authority::OwnAuthority;

use super::{S3Location, S3Store};
use crate::stand_in::{KEY, SECRET, Shared, fresh, run};
use crate::tests::location_of;

fn key(name: &str) -> ObjectKey {
    ObjectKey::new(BucketArea::Images, name).unwrap()
}

/// The stand-in behind a proxy with a certificate of its own: a store there, what it holds, and the proxy.
async fn behind_a_proxy() -> (S3Store, Shared, OwnAuthority) {
    let (direct, bucket) = fresh().await;
    let location = location_of(&direct);
    let proxy = OwnAuthority::before(&location.endpoint);
    let there = S3Location { endpoint: proxy.url.clone(), ..location };
    (S3Store::new(&there, KEY, SECRET, "").unwrap(), bucket, proxy)
}

/// Each request that reached `proxy`: its method and path, without what signed it.
fn reached(proxy: &OwnAuthority) -> Vec<String> {
    proxy.reached().iter().map(|call| call.split('?').next().unwrap().to_owned()).collect()
}

/// Why a store could not write, and that no signed URL is in it.
async fn refusal(store: &S3Store) -> String {
    let Err(StoreError::Unavailable { detail, .. }) = store.put(&key("x"), b"one".to_vec()).await else {
        panic!("it wrote there")
    };
    assert!(detail.contains("UnknownIssuer") && !detail.contains("X-Amz"), "{detail}");
    detail
}

#[test]
fn every_call_goes_by_the_named_authority_and_a_streamed_file_arrives_once_and_whole() {
    let dir = TempDir::new("s3-trust");
    let file = dir.path().join("file");
    run(async {
        let (store, bucket, proxy) = behind_a_proxy().await;
        let store = store.trusting(&Trust::new(Some(proxy.file())));
        let bytes: Vec<u8> = (0..3_000_000_u32).map(|n| (n % 251) as u8).collect();
        std::fs::write(&file, &bytes).unwrap();
        store.put_file(&key("file"), &file).await.unwrap();
        assert!(bucket.lock().unwrap().objects["images/file"] == bytes, "the file arrived whole");
        store.put(&key("x"), b"one".to_vec()).await.unwrap();
        assert_eq!(store.get(&key("x")).await.unwrap(), Some(b"one".to_vec()));
        assert_eq!(store.list("images/").await.unwrap(), [key("file"), key("x")]);
        std::fs::remove_file(&file).unwrap();
        assert!(store.get_file_at_most(&key("file"), &file, 3_000_000).await.unwrap());
        assert!(std::fs::read(&file).unwrap() == bytes, "the file came back whole");
        store.delete(&key("x")).await.unwrap();
        let (file, x) = ("/weft-test/images/file", "/weft-test/images/x");
        let each =
            [("PUT", file), ("PUT", x), ("GET", x), ("GET", "/weft-test/"), ("GET", file), ("DELETE", x)];
        assert_eq!(reached(&proxy), each.map(|(method, path)| format!("{method} {path}")));
    });
}

#[test]
fn a_store_told_nothing_or_of_another_authority_is_refused_and_the_bucket_sees_no_request() {
    run(async {
        let (store, _, proxy) = behind_a_proxy().await;
        assert!(!refusal(&store).await.contains("SSL_CERT_FILE"), "Mozilla's authorities alone");
        let another = OwnAuthority::start(|_| (200, "{}"));
        let why = refusal(&store.clone().trusting(&Trust::new(Some(another.file())))).await;
        assert!(why.contains(&another.file().display().to_string()), "{why}");
        assert_eq!(reached(&proxy), [""; 0]);
    });
}

/// The hosted control plane's stores: a bucket somebody named, held to public addresses.
#[test]
fn a_store_held_to_some_addresses_never_goes_by_a_named_authority() {
    run(async {
        let (store, _, proxy) = behind_a_proxy().await;
        let trust = Trust::new(Some(proxy.file()));
        let held = |store: S3Store| store.only_to(|ip| ip.is_loopback());
        for store in [held(store.clone()).trusting(&trust), held(store.trusting(&trust))] {
            assert!(!refusal(&store).await.contains("SSL_CERT_FILE"));
        }
        assert_eq!(reached(&proxy), [""; 0]);
    });
}
