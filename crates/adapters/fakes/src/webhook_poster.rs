//! A webhook poster that answers what a test scripts, and says how many POSTs were in flight at once.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Poll;

use weft_ports::{WebhookPostError, WebhookPoster};

use crate::lock;

/// One POST the poster was asked to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedPost {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone)]
enum Answer {
    Status(u16),
    Error(WebhookPostError),
}

/// A poster whose answer a test sets: success, an HTTP status, or a private address.
#[derive(Debug)]
pub struct MemoryWebhookPoster {
    answer: Mutex<Answer>,
    posts: Mutex<Vec<RecordedPost>>,
    /// When set, each POST waits until this many are in flight together (proves concurrent delivery).
    wait_for: Mutex<Option<usize>>,
    inflight: AtomicUsize,
    peak: AtomicUsize,
}

impl MemoryWebhookPoster {
    pub fn succeeding() -> Self {
        Self {
            answer: Mutex::new(Answer::Status(200)),
            posts: Mutex::new(Vec::new()),
            wait_for: Mutex::new(None),
            inflight: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
        }
    }

    pub fn succeed(&self, status: u16) {
        *lock(&self.answer) = Answer::Status(status);
    }

    pub fn fail_http(&self, status: u16) {
        *lock(&self.answer) = Answer::Error(WebhookPostError::Http(status));
    }

    pub fn fail_private(&self) {
        *lock(&self.answer) = Answer::Error(WebhookPostError::Private);
    }

    /// Each POST stays pending until `n` are in flight at once, then all proceed.
    pub fn wait_until_inflight(&self, n: usize) {
        *lock(&self.wait_for) = Some(n);
    }

    pub fn peak_inflight(&self) -> usize {
        self.peak.load(Ordering::SeqCst)
    }

    pub fn posts(&self) -> Vec<RecordedPost> {
        lock(&self.posts).clone()
    }
}

/// A POST in flight, no longer counted once it is let go of, answered or not.
struct Inflight<'a>(&'a MemoryWebhookPoster);

impl<'a> Inflight<'a> {
    fn one_more(poster: &'a MemoryWebhookPoster) -> Self {
        let now = poster.inflight.fetch_add(1, Ordering::SeqCst) + 1;
        poster.peak.fetch_max(now, Ordering::SeqCst);
        Self(poster)
    }
}

impl Drop for Inflight<'_> {
    fn drop(&mut self) {
        self.0.inflight.fetch_sub(1, Ordering::SeqCst);
    }
}

impl WebhookPoster for MemoryWebhookPoster {
    async fn post(&self, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<u16, WebhookPostError> {
        lock(&self.posts).push(RecordedPost {
            url: url.to_owned(),
            headers: headers.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect(),
            body: body.to_owned(),
        });
        let _inflight = Inflight::one_more(self);
        let wait_for = *lock(&self.wait_for);
        if let Some(need) = wait_for {
            std::future::poll_fn(|_| {
                if self.peak.load(Ordering::SeqCst) >= need { Poll::Ready(()) } else { Poll::Pending }
            })
            .await;
        }
        let answer = lock(&self.answer).clone();
        match answer {
            Answer::Status(code) if (200..300).contains(&code) => Ok(code),
            Answer::Status(code) => Err(WebhookPostError::Http(code)),
            Answer::Error(error) => Err(error),
        }
    }
}
