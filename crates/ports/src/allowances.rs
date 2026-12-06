//! Where each team's daily allowance of projects and servers is counted (decision 0088, `specs/tla/Allowance.tla`).

use std::future::Future;

use weft_domain::allowance::Added;
use weft_domain::{TeamId, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AllowanceStoreError {
    #[error("allowances are unavailable: {0}")]
    Unavailable(String),
}

/// What taking one of a team's allowance found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Took {
    /// Under the allowance: one more is taken now, under the id given, until it is given back or leaves the day.
    Slot,
    /// At the allowance: the oldest taken in the day, which leaves it a day after it was taken.
    Spent { oldest: Timestamp },
}

/// What each team took of its allowance, and when.
///
/// - `take` counts what `team` took of `kind` in the day before `now` (taken after `now` less
///   [`weft_domain::allowance::DAY`]) and, under `allowance`, keeps one more taken at `now` under `id`: the count and
///   the write are one step under a lock for the team and the kind, so of any number of takes at once, never more
///   than `allowance` find a slot (`Allowance.tla`'s `NeverPastTheAllowance`).
/// - What was taken counts for its day whatever became of what it added; only `give_back` frees it sooner, for a
///   request whose add was refused after all.
/// - Teams and kinds are counted apart.
pub trait AllowanceStore: Send + Sync {
    fn take(
        &self,
        team: &TeamId,
        kind: Added,
        allowance: u32,
        now: Timestamp,
        id: &str,
    ) -> impl Future<Output = Result<Took, AllowanceStoreError>> + Send;

    /// Frees the slot taken under `id`; nothing, when there is none.
    fn give_back(&self, id: &str) -> impl Future<Output = Result<(), AllowanceStoreError>> + Send;
}
