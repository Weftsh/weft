//! `BlobStore` in memory (decision 0058): the store signs a URL by remembering a grant for one method on one key
//! until its expiry, and answers a request to that URL itself (`answer`). A test that needs real HTTP serves
//! `answer` on a port of its own and tells the store where (`serve_at`).

use std::collections::BTreeMap;
use std::time::Duration;

use weft_domain::{ObjectKey, Timestamp};
use weft_ports::{
    BlobInfo, BlobStore, Listed, SignedFor, SignedUrl, StoreError, StoreOperation, signed_until,
};

use crate::{MemoryStore, lock};

/// Where signed URLs point until a test serves them: an address nothing answers at.
const NOWHERE: &str = "http://blobs.fake.invalid";

#[derive(Debug, Default)]
pub(crate) struct Grants {
    base: Option<String>,
    issued: u64,
    by_grant: BTreeMap<String, Grant>,
}

#[derive(Debug, Clone)]
struct Grant {
    method: SignedFor,
    key: ObjectKey,
    expires_at: Timestamp,
}

impl MemoryStore {
    /// From now on, sign URLs at `base` (`http://127.0.0.1:4801`), where the test serves `answer`.
    pub fn serve_at(&self, base: &str) {
        lock(&self.grants).base = Some(base.trim_end_matches('/').to_owned());
    }

    /// What a request of `method` to `url` (whole, or its path and query) answers at `now`, as S3 would: 403 for a
    /// URL this store did not sign for that method and key or that has expired, else the object (or 404) for a
    /// `GET` and 200 once `body` is kept for a `PUT`.
    pub fn answer(&self, method: &str, url: &str, body: Vec<u8>, now: Timestamp) -> (u16, Vec<u8>) {
        let Some(key) = self.redeem(method, url, now) else {
            return (403, b"AccessDenied".to_vec());
        };
        match method {
            "PUT" if self.check(StoreOperation::Put).is_ok() => {
                lock(&self.objects).insert(key, body);
                (200, Vec::new())
            }
            "GET" if self.check(StoreOperation::Get).is_ok() => match lock(&self.objects).get(&key) {
                Some(bytes) => (200, bytes.clone()),
                None => (404, b"NoSuchKey".to_vec()),
            },
            _ => (403, b"AccessDenied".to_vec()),
        }
    }

    /// The key a request may reach: the one its grant was signed for, when the URL names that key and the grant
    /// is for `method` and still good at `now`.
    fn redeem(&self, method: &str, url: &str, now: Timestamp) -> Option<ObjectKey> {
        let grants = lock(&self.grants);
        let base = grants.base.as_deref().unwrap_or(NOWHERE);
        let (path, query) = url.strip_prefix(base).unwrap_or(url).split_once('?')?;
        let token = query.split('&').find_map(|pair| pair.strip_prefix("grant="))?;
        let grant = grants.by_grant.get(token)?;
        let fits = grant.method.method() == method
            && path.trim_start_matches('/') == grant.key.as_str()
            && now < grant.expires_at;
        fits.then(|| grant.key.clone())
    }
}

impl BlobStore for MemoryStore {
    fn sign(&self, method: SignedFor, key: &ObjectKey, lasts: Duration, now: Timestamp) -> SignedUrl {
        let mut grants = lock(&self.grants);
        grants.issued += 1;
        let token = format!("g{}", grants.issued);
        let expires_at = signed_until(now, lasts);
        let url = format!("{}/{key}?grant={token}", grants.base.as_deref().unwrap_or(NOWHERE));
        grants.by_grant.insert(token, Grant { method, key: key.clone(), expires_at });
        SignedUrl { url, expires_at }
    }

    async fn list_sized(&self, prefix: &str, most: usize) -> Result<Listed, StoreError> {
        self.check(StoreOperation::List)?;
        let objects = lock(&self.objects);
        let mut matching = objects.iter().filter(|(key, _)| key.as_str().starts_with(prefix));
        let blobs: Vec<BlobInfo> = matching
            .by_ref()
            .take(most)
            .map(|(key, bytes)| BlobInfo { key: key.clone(), size: bytes.len() as u64, modified: None })
            .collect();
        Ok(Listed { blobs, more: matching.next().is_some() })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use weft_testkit::blob_store::{Answer, Asked, wall_clock};

    use super::*;

    fn run<F: std::future::Future>(future: F) -> F::Output {
        weft_testkit::block_on(future)
    }

    /// A fresh store, and requests answered by the store itself at the wall clock's time.
    async fn make() -> (Arc<MemoryStore>, impl Fn(Asked) -> Answer) {
        let store = Arc::new(MemoryStore::default());
        let serving = Arc::clone(&store);
        let fetch = move |asked: Asked| -> Answer {
            let answer = serving.answer(asked.method, &asked.url, asked.body, wall_clock());
            Box::pin(std::future::ready(answer))
        };
        (store, fetch)
    }

    weft_testkit::blob_store_contract!(async make(), run);

    #[test]
    fn signs_urls_where_the_test_serves_them() {
        let store = MemoryStore::default();
        store.serve_at("http://127.0.0.1:4801/");
        let key = ObjectKey::new(weft_domain::BucketArea::Blobs, "prj_1/a.txt").unwrap();
        let signed = store.sign(SignedFor::Put, &key, Duration::from_secs(60), Timestamp::from_millis(1_500));
        assert!(signed.url.starts_with("http://127.0.0.1:4801/blobs/prj_1/a.txt?grant="), "{}", signed.url);
        assert_eq!(signed.expires_at, Timestamp::from_millis(61_000));
        let path = signed.url.trim_start_matches("http://127.0.0.1:4801");
        assert_eq!(store.answer("PUT", path, b"x".to_vec(), Timestamp::from_millis(60_999)).0, 200);
        assert_eq!(store.answer("PUT", path, b"x".to_vec(), Timestamp::from_millis(61_000)).0, 403);
        assert!(!format!("{signed:?}").contains("grant"), "a signed URL is never shown by Debug");
    }
}
