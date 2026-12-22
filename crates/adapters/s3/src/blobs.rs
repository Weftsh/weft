//! `BlobStore` over S3 (decision 0058): URLs signed with SigV4 in the query for one method on one key, from the
//! instant the control plane's clock gives; and listings with each object's size and when it was written.

use std::future::Future;
use std::time::Duration;

use rusty_s3::S3Action;
use weft_domain::{ObjectKey, Timestamp};
use weft_ports::{
    BlobInfo, BlobStore, Listed, SignedFor, SignedUrl, StoreError, StoreOperation, signed_until,
};

use crate::limits::{Deadline, MOST_PAGES, endless};
use crate::{S3Store, blocking};

/// S3's own limit on how long a signed URL lasts.
const LONGEST_SIGNED: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The most keys S3 hands over in one page.
const PAGE: usize = 1000;

impl S3Store {
    fn list_sized_now(&self, prefix: &str, most: usize) -> Result<Listed, StoreError> {
        let full = self.full(prefix);
        let deadline = Deadline::within(self.answers_within);
        let mut blobs = Vec::new();
        let mut token: Option<String> = None;
        for page in 0..=MOST_PAGES {
            if page == MOST_PAGES {
                return Err(endless(&format!("in {MOST_PAGES} pages")));
            }
            // One more than shown, to know whether there is more.
            let ask = (most + 1).saturating_sub(blobs.len()).min(PAGE);
            let page = self.page(&full, token.as_deref(), Some(ask), deadline)?;
            blobs.extend(page.contents.iter().filter_map(|c| {
                let key = self.ours(&c.key)?;
                Some(BlobInfo {
                    key,
                    size: c.size.unwrap_or(0),
                    modified: c.last_modified.as_deref().and_then(written),
                })
            }));
            token = page.next_continuation_token;
            if token.is_none() || blobs.len() > most {
                break;
            }
        }
        // S3 lists in key order; a page that left keys out is put back in order all the same.
        blobs.sort_by(|a, b| a.key.cmp(&b.key));
        let more = blobs.len() > most;
        blobs.truncate(most);
        Ok(Listed { blobs, more })
    }
}

/// `now` as jiff's instant, which rusty-s3 signs with. One jiff cannot hold (past the year 9999) signs as the epoch,
/// so its URL has already expired rather than lasting for ever.
fn instant(now: Timestamp) -> jiff::Timestamp {
    i64::try_from(now.as_millis())
        .ok()
        .and_then(|millis| jiff::Timestamp::from_millisecond(millis).ok())
        .unwrap_or(jiff::Timestamp::UNIX_EPOCH)
}

/// When S3 says an object was written: `2026-12-04T10:15:00.000Z`.
fn written(text: &str) -> Option<Timestamp> {
    let at: jiff::Timestamp = text.parse().ok()?;
    u64::try_from(at.as_millisecond()).ok().map(Timestamp::from_millis)
}

impl BlobStore for S3Store {
    fn sign(&self, method: SignedFor, key: &ObjectKey, lasts: Duration, now: Timestamp) -> SignedUrl {
        let lasts = lasts.min(LONGEST_SIGNED);
        let full = self.full(key.as_str());
        let at = instant(now);
        let url = match method {
            SignedFor::Put => {
                self.bucket.put_object(Some(&self.credentials), &full).sign_with_time(lasts, &at)
            }
            SignedFor::Get => {
                self.bucket.get_object(Some(&self.credentials), &full).sign_with_time(lasts, &at)
            }
        };
        SignedUrl { url: url.to_string(), expires_at: signed_until(now, lasts) }
    }

    fn list_sized(
        &self,
        prefix: &str,
        most: usize,
    ) -> impl Future<Output = Result<Listed, StoreError>> + Send {
        let prefix = prefix.to_owned();
        blocking(self.clone(), StoreOperation::List, move |store| store.list_sized_now(&prefix, most))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_when_s3_says_an_object_was_written() {
        assert_eq!(written("2026-12-04T10:15:00.000Z"), Some(Timestamp::from_millis(1_796_379_300_000)));
        assert_eq!(written("2026-12-04T10:15:00Z"), Some(Timestamp::from_millis(1_796_379_300_000)));
        assert_eq!(written("yesterday"), None);
    }

    #[test]
    fn signs_as_of_the_instant_it_is_given() {
        assert_eq!(instant(Timestamp::from_millis(1_500)).as_millisecond(), 1_500);
        assert_eq!(instant(Timestamp::from_millis(u64::MAX)), jiff::Timestamp::UNIX_EPOCH);
    }
}
