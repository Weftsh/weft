//! A bucket at an endpoint its team runs, which answers whatever it likes: without end, a byte at a time, or with one
//! more page for ever. Each held the control plane's memory or its threads before (decision 0111).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::extract::RawQuery;
use axum::response::IntoResponse;
use tokio::sync::Semaphore;
use weft_ports::{BlobStore, MOST_HELD, ObjectStore, StoreError};
use weft_testkit::TempDir;
use weft_testkit::endless::Endless;
use weft_testkit::time_that_ran::Limit;

use super::{KEY, S3Location, S3Store, SECRET, key, run};
use crate::Turn;
use crate::limits::MOST_PAGES;

fn at(endpoint: &str) -> S3Store {
    let location = S3Location {
        endpoint: endpoint.to_owned(),
        region: "us-east-1".to_owned(),
        bucket: "weft".to_owned(),
    };
    S3Store::new(&location, KEY, SECRET, "").unwrap()
}

fn said<T: std::fmt::Debug>(answer: Result<T, StoreError>) -> String {
    match answer {
        Err(StoreError::Unavailable { detail, .. }) => detail,
        other => panic!("{other:?}"),
    }
}

#[test]
fn reads_no_more_of_an_object_without_end_than_it_was_asked_for() {
    run(async {
        let bucket = Endless::start();
        let refused = at(&bucket.url).get_at_most(&key("probe"), 4096).await;
        assert_eq!(said(refused), "it sent more than the 4096 bytes it may");
        bucket.assert_cut_off_at(4096);
        // Another bucket, as the first has counted its longest answer already and would pass with that.
        let bucket = Endless::start();
        assert!(at(&bucket.url).get(&key("held")).await.is_err());
        bucket.assert_cut_off_at(MOST_HELD);
    });
}

/// An endpoint whose every listing is empty and names another page.
async fn always_another_page() -> (String, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&asked);
    let app = axum::Router::new().fallback(move |RawQuery(_): RawQuery| {
        let page = counted.fetch_add(1, Ordering::SeqCst);
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
             <ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"><Name>weft</Name><Prefix></Prefix>\
             <KeyCount>0</KeyCount><MaxKeys>1000</MaxKeys><IsTruncated>true</IsTruncated>\
             <NextContinuationToken>after-{page}</NextContinuationToken></ListBucketResult>"
        );
        async move { ([("content-type", "application/xml")], body).into_response() }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (endpoint, asked)
}

#[test]
fn gives_up_on_a_listing_that_always_names_another_page() {
    run(async {
        let (endpoint, asked) = always_another_page().await;
        let store = at(&endpoint);
        let listed = Limit::of(Duration::from_secs(20)).wait_for(store.list_sized("blobs/", 10)).await;
        assert_eq!(
            said(listed.expect("still listing")),
            format!("the bucket's listing did not end in {MOST_PAGES} pages")
        );
        assert_eq!(asked.load(Ordering::SeqCst), MOST_PAGES);
        let listed = Limit::of(Duration::from_secs(20)).wait_for(store.list("blobs/")).await;
        assert!(said(listed.expect("still listing")).contains("did not end"));
        assert_eq!(asked.load(Ordering::SeqCst), 2 * MOST_PAGES);
    });
}

/// Starts an answer at once, then sends one byte of its body every 50 ms for ever.
fn trickling() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            std::thread::spawn(move || {
                use std::io::{Read, Write};
                let _asked = stream.read(&mut [0; 8192]);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n");
                while stream.write_all(b" ").is_ok() {
                    std::thread::sleep(Duration::from_millis(10));
                }
            });
        }
    });
    endpoint
}

#[test]
fn gives_up_on_a_listing_sent_a_byte_at_a_time() {
    run(async {
        let store = at(&trickling()).answering_within(Duration::from_millis(150));
        let limit = Limit::of(Duration::from_secs(5));
        assert!(store.list("").await.is_err());
        assert!(!limit.is_over(), "waited {:?}", limit.ran());
    });
}

fn turn(counted: &Arc<Semaphore>, none_left: &'static str) -> Turn {
    Turn { counted: Arc::clone(counted), none_left: Arc::new(|| none_left.to_owned()) }
}

/// The threads calls run on are the whole process's: a team whose bucket never answers holds its own turns, not them.
#[test]
fn holds_a_turn_until_the_call_itself_has_ended_and_refuses_what_finds_none() {
    run(async {
        let one = Arc::new(Semaphore::new(1));
        let slow = trickling();
        let its_own = || [turn(&one, "its own are all under way")];
        let store = at(&slow).answering_within(Duration::from_millis(400)).taking_turns(its_own());
        // Whoever asked goes away at once; the call it left behind still holds the thread, and the turn.
        // ast-grep-ignore: test-limit-counts-a-halt -- the moment after which it goes away, no limit.
        let left = tokio::time::timeout(Duration::from_millis(50), store.list("")).await;
        assert!(left.is_err());
        assert_eq!(one.available_permits(), 0);
        let impatient = at(&slow).answering_within(Duration::from_millis(20)).taking_turns(its_own());
        assert_eq!(said(impatient.list("").await), "its own are all under way");
        let waited = Limit::of(Duration::from_secs(10)).wait_for(one.acquire()).await;
        assert!(waited.is_ok(), "the call ended and kept its turn");
    });
}

/// A team whose bucket answers well is not told its own bucket is slow when what ran out is everybody's.
#[test]
fn a_call_that_finds_no_turn_says_which_there_was_none_of() {
    run(async {
        let (own, everyones) = (Arc::new(Semaphore::new(1)), Arc::new(Semaphore::new(1)));
        let store = at("http://127.0.0.1:9")
            .answering_within(Duration::from_millis(20))
            .taking_turns([turn(&own, "its own are taken"), turn(&everyones, "everybody's are taken")]);
        let held = everyones.acquire().await.unwrap();
        assert_eq!(said(store.list("").await), "everybody's are taken");
        assert_eq!(own.available_permits(), 1, "it gave its own back as it gave up");
        drop(held);
        let _held = own.acquire().await.unwrap();
        assert_eq!(said(store.list("").await), "its own are taken");
    });
}

#[test]
fn a_file_without_end_is_given_up_on_and_nothing_of_it_is_left_on_the_disk() {
    let (dir, bucket) = (TempDir::new("s3-endless"), Endless::start());
    let to = dir.path().join("fetched.tar.gz");
    run(async {
        let refused = at(&bucket.url).get_file_at_most(&key("probe"), &to, 4096).await;
        assert_eq!(said(refused), "it sent more than the 4096 bytes it may");
    });
    bucket.assert_cut_off_at(4096);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
