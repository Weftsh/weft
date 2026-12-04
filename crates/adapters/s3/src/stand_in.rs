//! An S3 stand-in on a local port, for the adapter's tests: it answers as S3 does (objects by path, ListObjectsV2
//! in pages of three, S3's XML errors), turns away a request whose SigV4 query signature is not its access key's
//! for that method, path and query, or has expired, and can be told to refuse one operation, as a bucket policy
//! without that permission would.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

use super::{S3Location, S3Store};

pub(crate) const KEY: &str = "AKIAWEFTTEST";
pub(crate) const SECRET: &str = "the-secret-key";
pub(crate) const BUCKET: &str = "weft-test";

/// When every object in the stand-in was written, as its listings say.
pub(crate) const WRITTEN: &str = "2026-12-04T10:15:00.000Z";

#[derive(Default)]
pub(crate) struct Bucket {
    pub(crate) objects: BTreeMap<String, Vec<u8>>,
    /// Operations a policy would refuse: `PUT`, `GET`, `DELETE` or `LIST`.
    pub(crate) refused: BTreeSet<&'static str>,
}

pub(crate) type Shared = Arc<Mutex<Bucket>>;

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

/// Every byte but letters, digits and `-._~` percent-encoded, as SigV4's canonical request has it.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn pairs(uri: &Uri) -> Vec<(String, String)> {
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

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn mac(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).unwrap();
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

/// Seconds since 1970 of SigV4's `20261204T101500Z`.
fn seconds_of(stamp: &str) -> Option<u64> {
    let digits = |range: std::ops::Range<usize>| stamp.get(range)?.parse::<i64>().ok();
    let (y, m, d) = (digits(0..4)?, digits(4..6)?, digits(6..8)?);
    let (hh, mm, ss) = (digits(9..11)?, digits(11..13)?, digits(13..15)?);
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    u64::try_from(days * 86_400 + hh * 3_600 + mm * 60 + ss).ok()
}

/// Why a request's signature does not stand, as S3 says it; `Ok` when it was signed with the stand-in's secret for
/// exactly this method, path, query and host, and has not expired.
fn check_signature(
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
) -> Result<(), (&'static str, &'static str)> {
    const MISMATCH: (&str, &str) =
        ("SignatureDoesNotMatch", "The request signature we calculated does not match");
    let pairs = pairs(uri);
    let q: BTreeMap<&str, &str> = pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let field = |name: &str| q.get(name).copied().ok_or(MISMATCH);
    if field("X-Amz-Algorithm")? != "AWS4-HMAC-SHA256" {
        return Err(MISMATCH);
    }
    let scope = field("X-Amz-Credential")?.strip_prefix(&format!("{KEY}/")).ok_or(MISMATCH)?;
    let (stamp, signed, signature) =
        (field("X-Amz-Date")?, field("X-Amz-SignedHeaders")?, field("X-Amz-Signature")?);
    let expires: u64 = field("X-Amz-Expires")?.parse().map_err(|_| MISMATCH)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    if seconds_of(stamp).ok_or(MISMATCH)?.saturating_add(expires) < now {
        return Err(("AccessDenied", "Request has expired"));
    }
    let mut query: Vec<String> = pairs
        .iter()
        .filter(|(k, _)| k != "X-Amz-Signature")
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect();
    query.sort();
    let path: Vec<String> = uri.path().split('/').map(|part| encode(&decode(part))).collect();
    let header_lines: String = signed
        .split(';')
        .map(|name| {
            let value = headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or_default();
            format!("{name}:{}\n", value.trim())
        })
        .collect();
    let canonical =
        [method.as_str(), &path.join("/"), &query.join("&"), &header_lines, signed, "UNSIGNED-PAYLOAD"]
            .join("\n");
    let to_sign = ["AWS4-HMAC-SHA256", stamp, scope, &hex(&Sha256::digest(canonical.as_bytes()))].join("\n");
    let mut parts = scope.split('/');
    let key = (0..4).fold(format!("AWS4{SECRET}").into_bytes(), |key, _| {
        mac(&key, parts.next().unwrap_or_default().as_bytes())
    });
    if hex(&mac(&key, to_sign.as_bytes())) == signature { Ok(()) } else { Err(MISMATCH) }
}

async fn s3(
    axum::extract::State(bucket): axum::extract::State<Shared>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err((code, message)) = check_signature(&method, &uri, &headers) {
        return error(StatusCode::FORBIDDEN, code, message);
    }
    let q: BTreeMap<String, String> = pairs(&uri).into_iter().collect();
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

/// ListObjectsV2, three keys a page (or fewer, as `max-keys` asks), continuing after the key a token names.
fn list(bucket: &Bucket, q: &BTreeMap<String, String>) -> Response {
    assert_eq!(q.get("list-type").map(String::as_str), Some("2"));
    let prefix = q.get("prefix").cloned().unwrap_or_default();
    let after = q.get("continuation-token").cloned().unwrap_or_default();
    let most = q.get("max-keys").map_or(3, |most| most.parse::<usize>().unwrap().min(3));
    let matching: Vec<&String> =
        bucket.objects.keys().filter(|k| k.starts_with(&prefix) && k.as_str() > after.as_str()).collect();
    let page: Vec<&String> = matching.iter().take(most).copied().collect();
    let truncated = matching.len() > page.len();
    let contents: String = page
        .iter()
        .map(|k| {
            let size = bucket.objects[*k].len();
            format!(
                "<Contents><Key>{}</Key><LastModified>{WRITTEN}</LastModified><Size>{size}</Size></Contents>",
                escape(k)
            )
        })
        .collect();
    let next = match page.last() {
        Some(last) if truncated => format!("<NextContinuationToken>{}</NextContinuationToken>", escape(last)),
        _ => String::new(),
    };
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         <Name>{BUCKET}</Name><Prefix>{}</Prefix><KeyCount>{}</KeyCount><MaxKeys>{most}</MaxKeys><IsTruncated>{truncated}</IsTruncated>\
         {contents}{next}</ListBucketResult>",
        escape(&prefix),
        page.len()
    );
    (StatusCode::OK, [("content-type", "application/xml")], body).into_response()
}

/// A stand-in on a port of its own, and a store over it with the stand-in's key under `prefix`.
pub(crate) async fn stand_in(prefix: &str) -> (S3Store, Shared) {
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
    (S3Store::new(&location, KEY, SECRET, prefix).unwrap(), bucket)
}

pub(crate) async fn fresh() -> (S3Store, Shared) {
    stand_in("").await
}

pub(crate) fn run<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

#[test]
fn reads_sigv4s_time_as_seconds_since_1970() {
    assert_eq!(seconds_of("19700101T000000Z"), Some(0));
    assert_eq!(seconds_of("20261204T101500Z"), Some(1_796_379_300));
    assert_eq!(seconds_of("20240229T235959Z"), Some(1_709_251_199));
    assert_eq!(seconds_of("soon"), None);
}
