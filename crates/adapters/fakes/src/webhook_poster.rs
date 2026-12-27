//! A webhook poster that answers what a test scripts.

use std::sync::Mutex;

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
}

impl MemoryWebhookPoster {
    pub fn succeeding() -> Self {
        Self { answer: Mutex::new(Answer::Status(200)), posts: Mutex::new(Vec::new()) }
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

    pub fn posts(&self) -> Vec<RecordedPost> {
        lock(&self.posts).clone()
    }
}

impl WebhookPoster for MemoryWebhookPoster {
    async fn post(&self, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<u16, WebhookPostError> {
        lock(&self.posts).push(RecordedPost {
            url: url.to_owned(),
            headers: headers.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect(),
            body: body.to_owned(),
        });
        let answer = lock(&self.answer).clone();
        match answer {
            Answer::Status(code) if (200..300).contains(&code) => Ok(code),
            Answer::Status(code) => Err(WebhookPostError::Http(code)),
            Answer::Error(error) => Err(error),
        }
    }
}
