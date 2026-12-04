//! The `BlobStore` contract. Every adapter runs it with `blob_store_contract!`, handing over the store and a way to
//! send a request to a URL it signed, as a client would:
//!
//! ```ignore
//! weft_testkit::blob_store_contract!(async make(), run);
//! ```
//!
//! `make` yields `(store, fetch)`; `fetch` takes an `Asked` and answers its status and body. A URL is signed from
//! the wall clock, as a real bucket checks it against its own.

use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use weft_domain::{BucketArea, ObjectKey, Timestamp};
use weft_ports::{BlobStore, SignedFor, signed_until};

/// A request a client sends to a signed URL.
#[derive(Debug, Clone)]
pub struct Asked {
    pub method: &'static str,
    pub url: String,
    pub body: Vec<u8>,
}

/// What the URL answered: its status and body.
pub type Answer = Pin<Box<dyn Future<Output = (u16, Vec<u8>)> + Send>>;

/// Sends a request to a URL, as a client would.
pub trait Fetch: Fn(Asked) -> Answer {}
impl<F: Fn(Asked) -> Answer> Fetch for F {}

/// Now, by the wall clock: what a bucket checks a signature's time against.
pub fn wall_clock() -> Timestamp {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    Timestamp::from_millis(u64::try_from(since.as_millis()).unwrap())
}

fn key(path: &str) -> ObjectKey {
    ObjectKey::new(BucketArea::Blobs, path).unwrap()
}

const HOUR: Duration = Duration::from_secs(3600);

async fn send(fetch: &impl Fetch, method: &'static str, url: &str, body: &[u8]) -> (u16, Vec<u8>) {
    fetch(Asked { method, url: url.to_owned(), body: body.to_vec() }).await
}

pub async fn what_a_put_url_stores_a_get_url_returns(store: &impl BlobStore, fetch: &impl Fetch) {
    let k = key("prj_1/avatars/ada.png");
    let put = store.sign(SignedFor::Put, &k, HOUR, wall_clock());
    assert_eq!(send(fetch, "PUT", &put.url, b"a picture").await.0, 200);
    assert_eq!(store.get(&k).await.unwrap(), Some(b"a picture".to_vec()), "it is an object like any other");
    let get = store.sign(SignedFor::Get, &k, HOUR, wall_clock());
    assert_eq!(send(fetch, "GET", &get.url, b"").await, (200, b"a picture".to_vec()));
    // A second put replaces it.
    assert_eq!(send(fetch, "PUT", &put.url, b"another").await.0, 200);
    assert_eq!(send(fetch, "GET", &get.url, b"").await, (200, b"another".to_vec()));
}

pub async fn a_get_url_for_nothing_answers_not_found(store: &impl BlobStore, fetch: &impl Fetch) {
    let get = store.sign(SignedFor::Get, &key("prj_1/nothing.txt"), HOUR, wall_clock());
    assert_eq!(send(fetch, "GET", &get.url, b"").await.0, 404);
}

pub async fn a_url_does_nothing_but_its_own_method(store: &impl BlobStore, fetch: &impl Fetch) {
    let k = key("prj_1/report.csv");
    store.put(&k, b"a,b".to_vec()).await.unwrap();
    let get = store.sign(SignedFor::Get, &k, HOUR, wall_clock());
    assert_eq!(send(fetch, "PUT", &get.url, b"overwritten").await.0, 403, "a GET URL cannot write");
    assert_eq!(store.get(&k).await.unwrap(), Some(b"a,b".to_vec()));
    let put = store.sign(SignedFor::Put, &k, HOUR, wall_clock());
    assert_eq!(send(fetch, "GET", &put.url, b"").await.0, 403, "a PUT URL cannot read");
}

pub async fn a_url_opens_its_own_key_alone(store: &impl BlobStore, fetch: &impl Fetch) {
    let (mine, theirs) = (key("prj_1/mine.txt"), key("prj_2/mine.txt"));
    store.put(&theirs, b"theirs".to_vec()).await.unwrap();
    let get = store.sign(SignedFor::Get, &mine, HOUR, wall_clock());
    let moved = get.url.replacen("prj_1", "prj_2", 1);
    assert_ne!(moved, get.url);
    assert_eq!(send(fetch, "GET", &moved, b"").await.0, 403);
    let put = store.sign(SignedFor::Put, &mine, HOUR, wall_clock());
    assert_eq!(send(fetch, "PUT", &put.url.replacen("prj_1", "prj_2", 1), b"x").await.0, 403);
    assert_eq!(store.get(&theirs).await.unwrap(), Some(b"theirs".to_vec()));
}

pub async fn a_url_stops_working_when_it_expires(store: &impl BlobStore, fetch: &impl Fetch) {
    let k = key("prj_1/old.txt");
    store.put(&k, b"old".to_vec()).await.unwrap();
    let two_hours_ago = wall_clock().minus(2 * HOUR);
    let get = store.sign(SignedFor::Get, &k, HOUR, two_hours_ago);
    assert_eq!(get.expires_at, signed_until(two_hours_ago, HOUR));
    assert!(get.expires_at < wall_clock());
    assert_eq!(send(fetch, "GET", &get.url, b"").await.0, 403);
    let put = store.sign(SignedFor::Put, &k, HOUR, two_hours_ago);
    assert_eq!(send(fetch, "PUT", &put.url, b"new").await.0, 403);
    assert_eq!(store.get(&k).await.unwrap(), Some(b"old".to_vec()));
}

pub async fn lists_sizes_under_a_prefix_in_order_and_says_when_there_is_more(
    store: &impl BlobStore,
    _fetch: &impl Fetch,
) {
    for (path, bytes) in [("prj_1/c.txt", 3), ("prj_1/a.txt", 1), ("prj_1/b.txt", 0), ("prj_10/z.txt", 9)] {
        store.put(&key(path), vec![b'x'; bytes]).await.unwrap();
    }
    let all = store.list_sized("blobs/prj_1/", 10).await.unwrap();
    let seen: Vec<(&str, u64)> = all.blobs.iter().map(|b| (b.key.as_str(), b.size)).collect();
    assert_eq!(seen, [("blobs/prj_1/a.txt", 1), ("blobs/prj_1/b.txt", 0), ("blobs/prj_1/c.txt", 3)]);
    assert!(!all.more);
    let first = store.list_sized("blobs/prj_1/", 2).await.unwrap();
    assert_eq!(first.blobs, all.blobs[..2]);
    assert!(first.more);
    assert_eq!(store.list_sized("blobs/prj_9/", 10).await.unwrap().blobs, []);
}

#[macro_export]
macro_rules! blob_store_contract {
    (async $make:expr, $run:path) => {
        mod blob_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__blob_cases!($make, $run; what_a_put_url_stores_a_get_url_returns,
                a_get_url_for_nothing_answers_not_found,
                a_url_does_nothing_but_its_own_method,
                a_url_opens_its_own_key_alone,
                a_url_stops_working_when_it_expires,
                lists_sizes_under_a_prefix_in_order_and_says_when_there_is_more);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __blob_cases {
    ($make:expr, $run:path; $($case:ident),+) => {
        $(
            #[test]
            fn $case() {
                $run(async {
                    let (store, fetch) = $make.await;
                    $crate::blob_store::$case(&store, &fetch).await;
                });
            }
        )+
    };
}
