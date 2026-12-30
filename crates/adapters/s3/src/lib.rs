//! `ObjectStore` over the S3 API: a team's own bucket on AWS S3, DigitalOcean Spaces, Cloudflare R2, Backblaze B2
//! or MinIO (PRD, "Bring your own S3"; decision 0046). Requests are signed with rusty-s3 (SigV4, in the query, good
//! for a few minutes) and sent with ureq; every key lives under the store's prefix, so one bucket can hold more
//! than Weft's objects. A 403 is named by the operation it refused, which is how a credential check says which
//! permission is missing. A store can be held to the addresses a test accepts (`only_to`): the hosted control
//! plane checks a bucket a customer named, and must never be pointed at its own network by it.

use std::fmt;
use std::future::Future;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusty_s3::actions::{ListObjectsV2, ListObjectsV2Response};
use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};
use ureq::unversioned::transport::DefaultConnector;
use weft_domain::ObjectKey;
use weft_ports::{
    MOST_REFUSAL, ObjectStore, StoreError, StoreOperation, copy_at_most, read_at_most, text_at_most,
};
use weft_reach::Trust;

use crate::limits::{
    ANSWERS_WITHIN, Deadline, LARGEST_PAGE, LONGEST, MOST_PAGES, Turns, client, configured, endless, time_for,
};
use crate::only::Only;

/// Where a bucket is: its S3 endpoint (`https://s3.eu-central-1.amazonaws.com`,
/// `https://fra1.digitaloceanspaces.com`, `https://<account>.r2.cloudflarestorage.com`, ...), region and name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct S3Location {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
}

/// Why a bucket's address cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum S3Error {
    #[error(
        "the endpoint must be an http or https address, such as https://s3.eu-central-1.amazonaws.com: {0}"
    )]
    BadEndpoint(String),
    #[error("the bucket cannot be reached at that endpoint: {0}")]
    BadBucket(String),
}

/// How long a signed request stays good: long enough for a large object to start moving.
const SIGNED_FOR: Duration = Duration::from_secs(15 * 60);

#[derive(Clone)]
pub struct S3Store {
    bucket: Bucket,
    credentials: Credentials,
    /// Empty, or ends with `/`.
    prefix: String,
    http: ureq::Agent,
    /// Whether it is held to some addresses (`only_to`).
    held: bool,
    /// `ANSWERS_WITHIN`, or less in a test.
    answers_within: Duration,
    turns: Turns,
}

impl fmt::Debug for S3Store {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("S3Store")
            .field("bucket", &self.bucket.base_url().as_str())
            .field("prefix", &self.prefix)
            .finish_non_exhaustive()
    }
}

impl S3Store {
    /// A store over `location`, read and written with the access key `key` and its `secret`, keeping every object
    /// under `prefix` (`weft/`, say; empty for the bucket's root). It trusts Mozilla's authorities alone.
    pub fn new(location: &S3Location, key: &str, secret: &str, prefix: &str) -> Result<Self, S3Error> {
        let endpoint =
            url::Url::parse(&location.endpoint).map_err(|e| S3Error::BadEndpoint(e.to_string()))?;
        // AWS addresses a bucket by host name; the others (and AWS too, for now) take it in the path.
        let style = if endpoint.host_str().is_some_and(|host| host.ends_with(".amazonaws.com")) {
            UrlStyle::VirtualHost
        } else {
            UrlStyle::Path
        };
        let bucket = Bucket::new(endpoint, style, location.bucket.clone(), location.region.clone())
            .map_err(|e| S3Error::BadBucket(e.to_string()))?;
        let prefix = prefix.trim_matches('/');
        let prefix = if prefix.is_empty() { String::new() } else { format!("{prefix}/") };
        Ok(Self {
            bucket,
            credentials: Credentials::new(key, secret),
            prefix,
            http: client(&Trust::default(), ANSWERS_WITHIN),
            held: false,
            answers_within: ANSWERS_WITHIN,
            turns: Turns::default(),
        })
    }

    /// The same store, taking the bucket's certificate as `trust` does (decision 2226). One held by `only_to` stays as it
    /// is: a control plane's calls to a bucket go by no authority but Mozilla's.
    #[must_use]
    pub fn trusting(mut self, trust: &Trust) -> Self {
        if !self.held {
            self.http = client(trust, self.answers_within);
        }
        self
    }

    /// The same store, connecting only to addresses `allowed` accepts, as the endpoint's name resolves at each
    /// request (so a name that changes its answer is judged again), and through no proxy, which would be judged in
    /// the endpoint's place.
    #[must_use]
    pub fn only_to(mut self, allowed: fn(IpAddr) -> bool) -> Self {
        // A bucket may close a connection kept for the next call just as that is written on it (#2234).
        let config = ureq::Agent::config_builder().max_idle_connections(0).timeout_global(Some(LONGEST));
        let config = configured(config, self.answers_within).proxy(None).build();
        self.http = ureq::Agent::with_parts(config, DefaultConnector::new(), Only { allowed });
        self.held = true;
        self
    }

    /// The same store, each of its calls taking one of every one of `turns`, in their order, for as long as it holds a
    /// thread: what keeps a bucket that answers nothing, or answers slowly for ever, from taking every thread of a
    /// process that opens buckets others named.
    #[must_use]
    pub fn taking_turns(mut self, turns: impl IntoIterator<Item = Turn>) -> Self {
        self.turns = turns.into_iter().collect();
        self
    }

    /// The same store, giving up on a request the bucket has not started answering within `within`.
    #[cfg(test)]
    fn answering_within(mut self, within: Duration) -> Self {
        self.answers_within = within;
        self.http = client(&Trust::default(), within);
        self
    }

    fn full(&self, key: &str) -> String {
        format!("{}{key}", self.prefix)
    }

    fn put_now(&self, key: &str, bytes: &[u8]) -> Result<(), StoreError> {
        let full = self.full(key);
        let url = self.bucket.put_object(Some(&self.credentials), &full).sign(SIGNED_FOR);
        let put =
            self.http.put(url.as_str()).config().timeout_global(Some(time_for(bytes.len() as u64))).build();
        match answered(StoreOperation::Put, put.send(bytes)) {
            Ok(_) => Ok(()),
            Err(Missing) => Err(unavailable(StoreOperation::Put, "the bucket does not exist".into())),
            Err(Refused(error)) => Err(error),
        }
    }

    fn get_now(&self, key: &str, most: u64) -> Result<Option<Vec<u8>>, StoreError> {
        let full = self.full(key);
        let url = self.bucket.get_object(Some(&self.credentials), &full).sign(SIGNED_FOR);
        let get = self.http.get(url.as_str()).config().timeout_global(Some(time_for(most))).build();
        match answered(StoreOperation::Get, get.call()) {
            Ok(mut response) => {
                let bytes = read_at_most(response.body_mut().as_reader(), most);
                bytes.map(Some).map_err(|e| unavailable(StoreOperation::Get, e.to_string()))
            }
            Err(Missing) => Ok(None),
            Err(Refused(error)) => Err(error),
        }
    }

    fn put_file_now(&self, key: &str, from: &Path) -> Result<(), StoreError> {
        // A file goes with its length, which S3 needs, and is read as it is sent, never held whole.
        let file = std::fs::File::open(from).map_err(|e| unavailable(StoreOperation::Put, e.to_string()))?;
        let full = self.full(key);
        let url = self.bucket.put_object(Some(&self.credentials), &full).sign(SIGNED_FOR);
        match answered(StoreOperation::Put, self.http.put(url.as_str()).send(file)) {
            Ok(_) => Ok(()),
            Err(Missing) => Err(unavailable(StoreOperation::Put, "the bucket does not exist".into())),
            Err(Refused(error)) => Err(error),
        }
    }

    fn get_file_now(&self, key: &str, to: &Path, most: u64) -> Result<bool, StoreError> {
        let full = self.full(key);
        let url = self.bucket.get_object(Some(&self.credentials), &full).sign(SIGNED_FOR);
        let mut response = match answered(StoreOperation::Get, self.http.get(url.as_str()).call()) {
            Ok(response) => response,
            Err(Missing) => return Ok(false),
            Err(Refused(error)) => return Err(error),
        };
        let part = part_beside(to);
        let copied = std::fs::File::create(&part).and_then(|mut file| {
            copy_at_most(response.body_mut().as_reader(), &mut file, most).map_err(std::io::Error::other)?;
            file.sync_all()
        });
        match copied.and_then(|()| std::fs::rename(&part, to)) {
            Ok(()) => Ok(true),
            Err(error) => {
                let _ = std::fs::remove_file(&part);
                Err(unavailable(StoreOperation::Get, error.to_string()))
            }
        }
    }

    fn delete_now(&self, key: &str) -> Result<(), StoreError> {
        let full = self.full(key);
        let url = self.bucket.delete_object(Some(&self.credentials), &full).sign(SIGNED_FOR);
        let delete = self.http.delete(url.as_str()).config().timeout_global(Some(time_for(0))).build();
        match answered(StoreOperation::Delete, delete.call()) {
            Ok(_) | Err(Missing) => Ok(()),
            Err(Refused(error)) => Err(error),
        }
    }

    /// One page of ListObjectsV2 under the full key prefix `full`, continuing after `token`, of at most `most`
    /// keys when given (S3's own most, a thousand, otherwise), within what is left of the whole listing's time.
    fn page(
        &self,
        full: &str,
        token: Option<&str>,
        most: Option<usize>,
        deadline: Deadline,
    ) -> Result<ListObjectsV2Response, StoreError> {
        let mut action = self.bucket.list_objects_v2(Some(&self.credentials));
        action.with_prefix(full);
        if let Some(token) = token {
            action.with_continuation_token(token);
        }
        if let Some(most) = most {
            action.with_max_keys(most);
        }
        let url = action.sign(SIGNED_FOR);
        let list = self.http.get(url.as_str()).config().timeout_global(Some(deadline.left()?)).build();
        let mut response = match answered(StoreOperation::List, list.call()) {
            Ok(response) => response,
            Err(Missing) => {
                return Err(unavailable(StoreOperation::List, "the bucket does not exist".into()));
            }
            Err(Refused(error)) => return Err(error),
        };
        let text = text_at_most(response.body_mut().as_reader(), LARGEST_PAGE)
            .map_err(|e| unavailable(StoreOperation::List, e.to_string()))?;
        ListObjectsV2::parse_response(&text).map_err(|e| {
            unavailable(StoreOperation::List, format!("the bucket's answer was not a listing: {e}"))
        })
    }

    /// One of Weft's keys from a key in the bucket; `None` for anything under the prefix that is not one (someone
    /// else's object).
    fn ours(&self, key: &str) -> Option<ObjectKey> {
        key.strip_prefix(&self.prefix).and_then(|key| ObjectKey::parse(key).ok())
    }

    fn list_now(&self, prefix: &str) -> Result<Vec<ObjectKey>, StoreError> {
        let full = self.full(prefix);
        let deadline = Deadline::within(self.answers_within);
        let mut keys = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..MOST_PAGES {
            let page = self.page(&full, token.as_deref(), None, deadline)?;
            keys.extend(page.contents.iter().filter_map(|c| self.ours(&c.key)));
            token = page.next_continuation_token;
            if token.is_none() {
                keys.sort();
                return Ok(keys);
            }
        }
        Err(endless(&format!("in {MOST_PAGES} pages")))
    }
}

/// Where a download is written until it is whole: a hidden file beside `to`.
fn part_beside(to: &Path) -> PathBuf {
    let name = to.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
    to.with_file_name(format!(".{name}.part"))
}

/// How a request that was answered went wrong.
enum Failed {
    /// 404: no such object (or bucket, which a listing says).
    Missing,
    Refused(StoreError),
}
use Failed::{Missing, Refused};

fn unavailable(operation: StoreOperation, detail: String) -> StoreError {
    StoreError::Unavailable { operation, detail }
}

/// The answer, if it was a success; otherwise what it means for `operation`.
fn answered(
    operation: StoreOperation,
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<ureq::http::Response<ureq::Body>, Failed> {
    let mut response = response.map_err(|e| Refused(unavailable(operation, e.to_string())))?;
    let status = response.status().as_u16();
    if (200..300).contains(&status) {
        return Ok(response);
    }
    let body = text_at_most(response.body_mut().as_reader(), MOST_REFUSAL).unwrap_or_default();
    let tag = |name: &str| {
        let open = format!("<{name}>");
        body.split_once(&open)
            .and_then(|(_, rest)| rest.split_once(&format!("</{name}>")))
            .map(|(v, _)| v.to_owned())
    };
    let code = tag("Code").unwrap_or_default();
    match status {
        403 if code != "SignatureDoesNotMatch" && code != "InvalidAccessKeyId" => {
            Err(Refused(StoreError::PermissionDenied { operation }))
        }
        404 if code != "NoSuchBucket" => Err(Missing),
        _ => {
            let message = tag("Message").unwrap_or_default();
            Err(Refused(unavailable(
                operation,
                format!("{status} {code}: {message}").trim_end_matches([':', ' ']).to_owned(),
            )))
        }
    }
}

/// Runs `work` on `store` where blocking is allowed: on tokio's blocking pool inside a runtime, once the store's turns
/// come, and at once outside one.
async fn blocking<T: Send + 'static>(
    store: S3Store,
    operation: StoreOperation,
    work: impl FnOnce(&S3Store) -> Result<T, StoreError> + Send + 'static,
) -> Result<T, StoreError> {
    if tokio::runtime::Handle::try_current().is_err() {
        return work(&store);
    }
    let turns = limits::take(&store.turns, operation, store.answers_within).await?;
    let working = tokio::task::spawn_blocking(move || {
        // Held by the thread itself: a caller that goes away leaves its call running, and still counted.
        let _held = turns;
        work(&store)
    });
    working.await.map_err(|e| unavailable(operation, e.to_string()))?
}

impl ObjectStore for S3Store {
    fn put(&self, key: &ObjectKey, bytes: Vec<u8>) -> impl Future<Output = Result<(), StoreError>> + Send {
        let key = key.to_string();
        blocking(self.clone(), StoreOperation::Put, move |store| store.put_now(&key, &bytes))
    }

    fn get_at_most(
        &self,
        key: &ObjectKey,
        most: u64,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, StoreError>> + Send {
        let key = key.to_string();
        blocking(self.clone(), StoreOperation::Get, move |store| store.get_now(&key, most))
    }

    fn delete(&self, key: &ObjectKey) -> impl Future<Output = Result<(), StoreError>> + Send {
        let key = key.to_string();
        blocking(self.clone(), StoreOperation::Delete, move |store| store.delete_now(&key))
    }

    fn list(&self, prefix: &str) -> impl Future<Output = Result<Vec<ObjectKey>, StoreError>> + Send {
        let prefix = prefix.to_owned();
        blocking(self.clone(), StoreOperation::List, move |store| store.list_now(&prefix))
    }

    fn put_file(&self, key: &ObjectKey, from: &Path) -> impl Future<Output = Result<(), StoreError>> + Send {
        let (key, from) = (key.to_string(), from.to_owned());
        blocking(self.clone(), StoreOperation::Put, move |store| store.put_file_now(&key, &from))
    }

    fn get_file_at_most(
        &self,
        key: &ObjectKey,
        to: &Path,
        most: u64,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send {
        let (key, to) = (key.to_string(), to.to_owned());
        blocking(self.clone(), StoreOperation::Get, move |store| store.get_file_now(&key, &to, most))
    }
}

mod blobs;
mod limits;
mod only;

pub use limits::Turn;

#[cfg(test)]
#[cfg(feature = "bucket")]
#[path = "bucket_tests.rs"]
mod bucket_tests;
#[cfg(test)]
mod closing_tests;
#[cfg(test)]
mod stand_in;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod trust_tests;
