//! The adapter against an S3 stand-in on a local port (`stand_in.rs`), which answers as S3 does and checks every
//! request's SigV4 signature, method and expiry.

use std::time::Duration;

use weft_domain::{BucketArea, ObjectKey};
use weft_ports::{ObjectStore, StoreError, StoreOperation};
use weft_testkit::blob_store::{Answer, Asked};
use weft_testkit::time_that_ran::Limit;

use super::{S3Location, S3Store};
use weft_ports::BlobStore;

use crate::stand_in::{BUCKET, KEY, SECRET, fresh, run, stand_in};

weft_testkit::object_store_contract!(async fresh(), run);

/// A request to a signed URL, as a client sends it: with no credentials of its own, the URL is all it has.
fn fetch(asked: Asked) -> Answer {
    Box::pin(async move {
        tokio::task::spawn_blocking(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
            let answer = match asked.method {
                "PUT" => agent.put(&asked.url).send(&asked.body[..]),
                _ => agent.get(&asked.url).call(),
            };
            let mut answer = answer.unwrap();
            (answer.status().as_u16(), answer.body_mut().read_to_vec().unwrap())
        })
        .await
        .unwrap()
    })
}

async fn signing() -> (S3Store, fn(Asked) -> Answer) {
    (fresh().await.0, fetch)
}

weft_testkit::blob_store_contract!(async signing(), run);

#[test]
fn lists_each_blobs_size_and_when_it_was_written_across_pages() {
    run(async {
        let (store, _) = stand_in("weft").await;
        for name in ["a", "b", "c", "d", "e"] {
            store.put(&key(&format!("prj_1/{name}.txt")), name.repeat(2).into_bytes()).await.unwrap();
        }
        // Pages of three: four is the first page and one of the next.
        let listed = store.list_sized("blobs/prj_1/", 4).await.unwrap();
        let names: Vec<&str> = listed.blobs.iter().map(|b| b.key.as_str()).collect();
        assert_eq!(
            names,
            ["blobs/prj_1/a.txt", "blobs/prj_1/b.txt", "blobs/prj_1/c.txt", "blobs/prj_1/d.txt"]
        );
        assert!(listed.more);
        assert!(listed.blobs.iter().all(|b| b.size == 2));
        let written = weft_domain::Timestamp::from_millis(1_796_379_300_000);
        assert!(listed.blobs.iter().all(|b| b.modified == Some(written)));
        assert!(!store.list_sized("blobs/prj_1/", 5).await.unwrap().more);
    });
}

#[test]
fn a_signature_made_with_another_secret_is_refused() {
    run(async {
        let (store, _) = fresh().await;
        let forged = S3Store::new(&location_of(&store), KEY, "not-the-secret", "").unwrap();
        let answer = forged.put(&key("x"), b"one".to_vec()).await;
        assert!(
            matches!(&answer, Err(StoreError::Unavailable { detail, .. }) if detail.contains("SignatureDoesNotMatch")),
            "{answer:?}"
        );
    });
}

fn key(path: &str) -> ObjectKey {
    ObjectKey::new(BucketArea::Blobs, path).unwrap()
}

#[test]
fn keeps_every_object_under_its_prefix_and_lists_only_weft_keys_there() {
    run(async {
        let (store, bucket) = stand_in("/weft/").await;
        store.put(&key("a"), b"one".to_vec()).await.unwrap();
        {
            let mut bucket = bucket.lock().unwrap();
            assert!(bucket.objects.contains_key("weft/blobs/a"), "{:?}", bucket.objects.keys());
            // Someone else's objects in the same bucket, and one under the prefix that is not a key of Weft's.
            bucket.objects.insert("photos/cat.jpg".to_owned(), Vec::new());
            bucket.objects.insert("weft/notes.txt".to_owned(), Vec::new());
        }
        assert_eq!(store.list("").await.unwrap(), vec![key("a")]);
        assert_eq!(store.get(&key("a")).await.unwrap(), Some(b"one".to_vec()));
    });
}

#[test]
fn names_the_operation_a_bucket_policy_refuses() {
    run(async {
        for (refused, operation) in [
            ("PUT", StoreOperation::Put),
            ("GET", StoreOperation::Get),
            ("DELETE", StoreOperation::Delete),
            ("LIST", StoreOperation::List),
        ] {
            let (store, bucket) = fresh().await;
            bucket.lock().unwrap().refused.insert(refused);
            let answer = match operation {
                StoreOperation::Put => store.put(&key("x"), Vec::new()).await,
                StoreOperation::Get => store.get(&key("x")).await.map(drop),
                StoreOperation::Delete => store.delete(&key("x")).await,
                StoreOperation::List => store.list("").await.map(drop),
            };
            assert_eq!(answer, Err(StoreError::PermissionDenied { operation }), "{refused}");
        }
    });
}

#[test]
fn says_a_wrong_secret_or_a_missing_bucket_is_not_a_missing_permission() {
    run(async {
        let (store, _) = fresh().await;
        let other = S3Location { bucket: "nobodys".to_owned(), ..location_of(&store) };
        let missing = S3Store::new(&other, KEY, SECRET, "").unwrap();
        let answer = missing.put(&key("x"), Vec::new()).await;
        assert!(
            matches!(&answer, Err(StoreError::Unavailable { detail, .. }) if detail.contains("NoSuchBucket")),
            "{answer:?}"
        );
        let wrong = S3Store::new(&location_of(&store), "AKIASOMEONEELSE", "x", "").unwrap();
        let answer = wrong.get(&key("x")).await;
        assert!(
            matches!(&answer, Err(StoreError::Unavailable { detail, .. }) if detail.contains("SignatureDoesNotMatch")),
            "{answer:?}"
        );
    });
}

pub(crate) fn location_of(store: &S3Store) -> S3Location {
    let url = store.bucket.base_url();
    let endpoint = format!("{}://{}", url.scheme(), url.host_str().unwrap())
        + &url.port().map(|p| format!(":{p}")).unwrap_or_default();
    S3Location { endpoint, region: "eu-central-1".to_owned(), bucket: BUCKET.to_owned() }
}

#[test]
fn held_to_public_addresses_it_never_connects_to_a_private_one() {
    run(async {
        let (store, bucket) = fresh().await;
        let public_only = store.clone().only_to(|ip| !ip.is_loopback());
        let answer = public_only.put(&key("x"), b"one".to_vec()).await;
        assert!(
            matches!(&answer, Err(StoreError::Unavailable { detail, .. }) if detail.contains("not at a public address")),
            "{answer:?}"
        );
        assert!(bucket.lock().unwrap().objects.is_empty());
        // The same store, allowed the stand-in's address, reaches it.
        store.only_to(|ip| ip.is_loopback()).put(&key("x"), b"one".to_vec()).await.unwrap();
    });
}

#[test]
fn refuses_an_endpoint_that_is_not_an_address_and_never_shows_the_secret() {
    let location =
        S3Location { endpoint: "s3.example".to_owned(), region: "auto".to_owned(), bucket: "b".to_owned() };
    assert!(S3Store::new(&location, KEY, "x", "").is_err());
    let location = S3Location { endpoint: "https://s3.example".to_owned(), ..location };
    let store = S3Store::new(&location, KEY, "the-secret-key", "weft").unwrap();
    let shown = format!("{store:?}");
    assert!(!shown.contains("the-secret-key") && !shown.contains(KEY), "{shown}");
}

#[test]
fn addresses_an_aws_bucket_by_host_and_any_other_by_path() {
    let aws = S3Location {
        endpoint: "https://s3.eu-central-1.amazonaws.com".to_owned(),
        region: "eu-central-1".to_owned(),
        bucket: "acme-weft".to_owned(),
    };
    let store = S3Store::new(&aws, KEY, "x", "").unwrap();
    assert_eq!(store.bucket.base_url().as_str(), "https://acme-weft.s3.eu-central-1.amazonaws.com/");
    let r2 = S3Location {
        endpoint: "https://abc.r2.cloudflarestorage.com".to_owned(),
        region: "auto".to_owned(),
        ..aws
    };
    let store = S3Store::new(&r2, KEY, "x", "").unwrap();
    assert_eq!(store.bucket.base_url().as_str(), "https://abc.r2.cloudflarestorage.com/acme-weft/");
}

#[test]
fn never_follows_a_redirect_off_its_endpoint() {
    run(async {
        let vendor = weft_testkit::redirect::Redirecting::start();
        let location = S3Location {
            endpoint: vendor.url.clone(),
            bucket: "weft".to_owned(),
            region: "us-east-1".to_owned(),
        };
        let store = S3Store::new(&location, KEY, SECRET, "").unwrap();
        assert!(store.get(&key("x")).await.is_err());
        assert!(store.put(&key("x"), b"kept".to_vec()).await.is_err());
        vendor.assert_nothing_followed();
    });
}

/// A bucket out of reach mid-connection, or a connection kept from before it went: each request is taken, and nothing
/// ever comes back. Before, a call waited out `LONGEST`, half an hour, and a build waited with it.
#[test]
fn gives_up_on_a_bucket_that_takes_a_request_and_never_answers() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let held: Vec<_> = listener.incoming().collect();
        drop(held);
    });
    let location = S3Location { endpoint, region: "us-east-1".to_owned(), bucket: "weft".to_owned() };
    let store =
        S3Store::new(&location, KEY, SECRET, "").unwrap().answering_within(Duration::from_millis(300));
    let (done, said) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        run(async {
            let answers = (
                store.get(&key("x")).await.is_err(),
                store.list("").await.is_err(),
                store.put(&key("x"), b"kept".to_vec()).await.is_err(),
            );
            done.send(answers).unwrap();
        });
    });
    let answers =
        Limit::of(Duration::from_secs(10)).recv(&said).expect("still waiting on the bucket after 10 s");
    assert_eq!(answers, (true, true, true));
}

#[path = "hostile_tests.rs"]
mod hostile;
