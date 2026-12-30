//! What bounds a call to a bucket: how long it may take, how much of its answer is read, and how many run at once. The
//! bucket is whatever a team named (decision 0046), so none of the three is left to it (decision 0111).

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use ureq::config::ConfigBuilder;
use ureq::typestate::AgentScope;
use weft_ports::{StoreError, StoreOperation};
use weft_reach::Trust;

use crate::unavailable;

/// How long a bucket may take to start answering a request it was sent. S3 and those like it answer in well under a
/// second, so a bucket silent this long has stopped answering (out of reach mid-connection, or a kept connection the
/// far end has forgotten), and the request is given up on rather than waiting out `LONGEST`.
pub(crate) const ANSWERS_WITHIN: Duration = Duration::from_secs(30);

/// The most a single request may take, a large snapshot's upload included.
pub(crate) const LONGEST: Duration = Duration::from_secs(30 * 60);

/// The slowest link worth waiting on, in bytes a second (32 KB, a quarter of a megabit): what a call that moves an
/// object held in memory is timed by. An agent on a home's uplink keeps its largest cache file, 32 MB, in the 17 minutes
/// that takes, and only what is over 57 MB meets `LONGEST` first. What the control plane itself reads of a team's bucket
/// is a few kilobytes, so nothing there is waited on for much over `ANSWERS_WITHIN`.
const SLOWEST: u64 = 32 * 1024;

/// The most one page of a listing may be: a thousand keys of a kilobyte each, escaped, and what S3 says of each.
pub(crate) const LARGEST_PAGE: u64 = 8 * 1024 * 1024;

/// The most pages one listing walks: a hundred thousand of a bucket's objects, far more than any prefix Weft lists.
pub(crate) const MOST_PAGES: usize = 100;

/// How long a call that moves `bytes`, held in memory, may take from its start to the end of its answer.
pub(crate) fn time_for(bytes: u64) -> Duration {
    ANSWERS_WITHIN.saturating_add(Duration::from_secs(bytes / SLOWEST)).min(LONGEST)
}

/// The settings of a store's client, which gives up on a bucket that has not started answering within `answers_within`.
/// Whoever makes one says `LONGEST` there.
pub(crate) fn configured(
    config: ConfigBuilder<AgentScope>,
    answers_within: Duration,
) -> ConfigBuilder<AgentScope> {
    config
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(answers_within))
        // The endpoint alone: a redirect is never followed (decision 0111).
        .max_redirects(0)
        // Each call on a connection of its own: a bucket may close one kept for the next just as that call is written
        // on it (#2234).
        .max_idle_connections(0)
}

/// A client with those settings that goes by `trust`.
pub(crate) fn client(trust: &Trust, answers_within: Duration) -> ureq::Agent {
    trust.agent(|config| configured(config.timeout_global(Some(LONGEST)), answers_within))
}

/// How long a whole listing has, however many pages it takes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Deadline {
    at: Instant,
    within: Duration,
}

impl Deadline {
    pub(crate) fn within(within: Duration) -> Self {
        Self { at: Instant::now() + within, within }
    }

    /// What is left of it for the next page, or the refusal once nothing is.
    pub(crate) fn left(&self) -> Result<Duration, StoreError> {
        let left = self.at.saturating_duration_since(Instant::now());
        if left.is_zero() {
            Err(endless(&format!("within {} seconds", self.within.as_secs())))
        } else {
            Ok(left)
        }
    }
}

/// The refusal of a listing that does not end.
pub(crate) fn endless(within: &str) -> StoreError {
    unavailable(StoreOperation::List, format!("the bucket's listing did not end {within}"))
}

/// One of the turns a store's calls each take: what counts them, and what a call that waited in vain for one says. Whose
/// calls hold it is known to whoever made it, not here.
#[derive(Clone)]
pub struct Turn {
    pub counted: Arc<Semaphore>,
    pub none_left: Arc<dyn Fn() -> String + Send + Sync>,
}

impl std::fmt::Debug for Turn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Turn").field("counted", &self.counted).finish_non_exhaustive()
    }
}

/// The turns a store's calls take: one of each, held until the call has ended, not only until whoever asked has gone.
/// Each call holds a thread for as long as the bucket makes it wait, so a process that opens buckets others named holds
/// each of them to a few at once.
pub(crate) type Turns = Arc<[Turn]>;

/// Waits for `operation`'s turns, no longer than a bucket has to answer; past that, says which there was none of.
pub(crate) async fn take(
    turns: &Turns,
    operation: StoreOperation,
    within: Duration,
) -> Result<Vec<OwnedSemaphorePermit>, StoreError> {
    let mut held = Vec::with_capacity(turns.len());
    if turns.is_empty() {
        return Ok(held);
    }
    let until = tokio::time::Instant::now() + within;
    for turn in turns.iter() {
        match tokio::time::timeout_at(until, Arc::clone(&turn.counted).acquire_owned()).await {
            Ok(Ok(taken)) => held.push(taken),
            _ => return Err(unavailable(operation, (turn.none_left)())),
        }
    }
    Ok(held)
}

#[cfg(test)]
mod tests {
    use weft_ports::MOST_HELD;

    use super::*;

    /// An agent on a slow uplink still keeps the largest file its caches may hold (32 MB, decision 0106).
    #[test]
    fn a_call_has_time_for_what_it_moves_over_a_slow_link() {
        const MB: u64 = 1024 * 1024;
        assert_eq!(time_for(0), ANSWERS_WITHIN);
        assert_eq!(time_for(4096), ANSWERS_WITHIN, "a probe is not waited on for longer than its answer");
        assert_eq!(time_for(32 * MB), Duration::from_secs(30 + 1024));
        assert_eq!(time_for(MOST_HELD), LONGEST, "and none past the most of any call");
    }
}
