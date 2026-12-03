//! The adapter against an S3 stand-in on a local port: it answers as S3 does (objects by path, ListObjectsV2 in
//! pages of three, S3's XML errors), turns away a request not signed with SigV4 for its access key, and can be
//! told to refuse one operation, as a bucket policy without that permission would.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::{Arc, Mutex};

use axum::body::{Body, Bytes};
use axum::http::{Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use weft_domain::{BucketArea, ObjectKey};
use weft_ports::{ObjectStore, StoreError, StoreOperation};

use super::{S3Location, S3Store};

const KEY: &str = "AKIAWEFTTEST";
const BUCKET: &str = "weft-test";

#[derive(Default)]
struct Bucket {
    objects: BTreeMap<String, Vec<u8>>,
    /// Operations a policy would refuse: `PUT`, `GET`, `DELETE` or `LIST`.
    refused: BTreeSet<&'static str>,
}

type Shared = Arc<Mutex<Bucket>>;

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap();
                out.push(u8::from_str_radix(hex, 16).unwrap());
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap()
}

fn query(uri: &Uri) -> BTreeMap<String, String> {
    uri.query()
        .unwrap_or_default()
        .split('&')
        .filter_map(|pair| pair.split_once('=').or(Some((pair, ""))))
        .filter(|(k, _)| !k.is_empty())
        .map(|(k, v)| (decode(k), decode(v)))
        .collect()
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Error><Code>{code}</Code><Message>{message}</Message></Error>"
    );
    (status, [("content-type", "application/xml")], body).into_response()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

async fn s3(
    axum::extract::State(bucket): axum::extract::State<Shared>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let q = query(&uri);
    let signed = q.get("X-Amz-Algorithm").map(String::as_str) == Some("AWS4-HMAC-SHA256")
        && q.get("X-Amz-Credential")
            .is_some_and(|c| c.starts_with(&format!("{KEY}/")) && c.ends_with("/s3/aws4_request"))
        && q.get("X-Amz-Signature").is_some_and(|s| s.len() == 64);
    if !signed {
        return error(
            StatusCode::FORBIDDEN,
            "SignatureDoesNotMatch",
            "The request signature we calculated does not match",
        );
    }
    let path = decode(uri.path());
    let Some(rest) = path.strip_prefix(&format!("/{BUCKET}")) else {
        return error(StatusCode::NOT_FOUND, "NoSuchBucket", "The specified bucket does not exist");
    };
    let key = rest.trim_start_matches('/').to_owned();
    let operation = match (&method, key.is_empty()) {
        (&Method::GET, true) => "LIST",
        (&Method::PUT, false) => "PUT",
        (&Method::GET, false) => "GET",
        (&Method::DELETE, false) => "DELETE",
        _ => return error(StatusCode::METHOD_NOT_ALLOWED, "MethodNotAllowed", "not here"),
    };
    let mut bucket = bucket.lock().unwrap();
    if bucket.refused.contains(operation) {
        return error(StatusCode::FORBIDDEN, "AccessDenied", "Access Denied");
    }
    match operation {
        "PUT" => {
            bucket.objects.insert(key, body.to_vec());
            StatusCode::OK.into_response()
        }
        "GET" => match bucket.objects.get(&key) {
            Some(bytes) => (StatusCode::OK, Body::from(bytes.clone())).into_response(),
            None => error(StatusCode::NOT_FOUND, "NoSuchKey", "The specified key does not exist."),
        },
        "DELETE" => {
            bucket.objects.remove(&key);
            StatusCode::NO_CONTENT.into_response()
        }
        _ => list(&bucket, &q),
    }
}

/// ListObjectsV2, three keys a page, continuing after the key a token names.
fn list(bucket: &Bucket, q: &BTreeMap<String, String>) -> Response {
    assert_eq!(q.get("list-type").map(String::as_str), Some("2"));
    let prefix = q.get("prefix").cloned().unwrap_or_default();
    let after = q.get("continuation-token").cloned().unwrap_or_default();
    let matching: Vec<&String> =
        bucket.objects.keys().filter(|k| k.starts_with(&prefix) && k.as_str() > after.as_str()).collect();
    let page: Vec<&String> = matching.iter().take(3).copied().collect();
    let truncated = matching.len() > page.len();
    let contents: String = page
        .iter()
        .map(|k| {
            format!("<Contents><Key>{}</Key><Size>{}</Size></Contents>", escape(k), bucket.objects[*k].len())
        })
        .collect();
    let next = if truncated {
        format!("<NextContinuationToken>{}</NextContinuationToken>", escape(page[2]))
    } else {
        String::new()
    };
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         <Name>{BUCKET}</Name><Prefix>{}</Prefix><KeyCount>{}</KeyCount><MaxKeys>3</MaxKeys><IsTruncated>{truncated}</IsTruncated>\
         {contents}{next}</ListBucketResult>",
        escape(&prefix),
        page.len()
    );
    (StatusCode::OK, [("content-type", "application/xml")], body).into_response()
}

/// A stand-in on a port of its own, and a store over it with `secret`'s key under `prefix`.
async fn stand_in(prefix: &str) -> (S3Store, Shared) {
    let bucket = Shared::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    // S3 takes up to 5 GB in one PUT; axum turns away anything over 2 MB unless told otherwise.
    let app = axum::Router::new()
        .fallback(s3)
        .layer(axum::extract::DefaultBodyLimit::disable())
        .with_state(Arc::clone(&bucket));
    tokio::spawn(async move { axum::serve(listener, app).await });
    let location = S3Location { endpoint, region: "eu-central-1".to_owned(), bucket: BUCKET.to_owned() };
    (S3Store::new(&location, KEY, "the-secret-key", prefix).unwrap(), bucket)
}

async fn fresh() -> (S3Store, Shared) {
    stand_in("").await
}

fn run<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::object_store_contract!(async fresh(), run);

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
        let missing = S3Store::new(&other, KEY, "the-secret-key", "").unwrap();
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

fn location_of(store: &S3Store) -> S3Location {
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
