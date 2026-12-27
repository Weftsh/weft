//! Where idempotency keys and the answers given under them are kept (decision 0031).

use std::collections::BTreeSet;
use std::future::Future;

use weft_domain::Timestamp;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdempotencyStoreError {
    #[error("idempotency keys are unavailable: {0}")]
    Unavailable(String),
}

/// What a request found under its key when it tried to take it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken {
    /// The key was free (or its record had expired): this request has it, and runs.
    Fresh,
    /// Another request has the key and has not answered: still running, or cut off by a crash.
    InFlight,
    /// A request answered under the key: what it was (its fingerprint) and what it answered.
    Answered { fingerprint: String, status: u16, sealed_body: Vec<u8> },
}

/// Keys by scope (whose they are), each held by one request at a time.
///
/// - `take` is one atomic insert-if-absent: of any number of requests taking the same free key at once,
///   exactly one finds it `Fresh`. A record taken before `expired_before` counts as free.
/// - `taken` says which of `keys` a `take` would not find `Fresh`, for a caller with many at hand. It takes none: another
///   request may take a free one right after, so only `take` says whose a key is.
/// - `answer` records what the holder answered; later takes find it `Answered`.
/// - `give_back` frees a key whose request has not answered (it failed before changing anything).
/// - Keys are per scope: the same key in two scopes is two keys.
/// - `forget_before` drops every record taken before a time, whoever's: an answer is kept its day and no longer, also
///   for a caller that never comes back. It says how many went.
pub trait IdempotencyStore: Send + Sync {
    fn take(
        &self,
        scope: &str,
        key: &str,
        fingerprint: &str,
        now: Timestamp,
        expired_before: Timestamp,
    ) -> impl Future<Output = Result<Taken, IdempotencyStoreError>> + Send;

    fn taken(
        &self,
        scope: &str,
        keys: &[String],
        expired_before: Timestamp,
    ) -> impl Future<Output = Result<BTreeSet<String>, IdempotencyStoreError>> + Send;

    fn answer(
        &self,
        scope: &str,
        key: &str,
        status: u16,
        sealed_body: Vec<u8>,
    ) -> impl Future<Output = Result<(), IdempotencyStoreError>> + Send;

    fn give_back(
        &self,
        scope: &str,
        key: &str,
    ) -> impl Future<Output = Result<(), IdempotencyStoreError>> + Send;

    fn forget_before(&self, at: Timestamp)
    -> impl Future<Output = Result<u64, IdempotencyStoreError>> + Send;
}
