//! Referral codes and attributed signups (decision 0198).

use std::future::Future;
use std::time::Duration;

use weft_domain::{GitHubLogin, Referral, ReferralCode, TeamId, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReferralStoreError {
    #[error("referrals are unavailable: {0}")]
    Unavailable(String),
}

/// Each person's referral code and the teams attributed to them.
///
/// - `code_for` reads a login's code, if any; `ensure_code` keeps one (insert-if-absent).
/// - `by_code` finds who owns a code.
/// - `attribute` records a referred team under a referrer (unique on the team: a second call changes nothing).
/// - `referral_for_team` / `referrals_of` / `settle_award` / `move_award` / `mark_credited` hold the reward and its
///   standing.
/// - `take_waiting` gives those that still wait for their credit, whoever referred them, each once in a while.
pub trait ReferralStore: Send + Sync {
    fn code_for(
        &self,
        login: &GitHubLogin,
    ) -> impl Future<Output = Result<Option<ReferralCode>, ReferralStoreError>> + Send;

    fn ensure_code(
        &self,
        code: &ReferralCode,
    ) -> impl Future<Output = Result<ReferralCode, ReferralStoreError>> + Send;

    fn by_code(
        &self,
        code: &str,
    ) -> impl Future<Output = Result<Option<ReferralCode>, ReferralStoreError>> + Send;

    /// Records the attribution when the referred team has none yet. Answers the kept row (existing or new).
    fn attribute(
        &self,
        referral: Referral,
    ) -> impl Future<Output = Result<Referral, ReferralStoreError>> + Send;

    fn referral_for_team(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Option<Referral>, ReferralStoreError>> + Send;

    fn referrals_of(
        &self,
        referrer: &GitHubLogin,
    ) -> impl Future<Output = Result<Vec<Referral>, ReferralStoreError>> + Send;

    /// Takes at most `limit` of the pending referrals, settled or not, and keeps that they were taken at `now`, in one
    /// step: of two calls at once, none is given to both. Those never taken go first, the oldest made first, then the
    /// one taken longest ago; one taken less than `again_after` before `now` is not given. One that cannot be read is
    /// left out, and counts as taken.
    fn take_waiting(
        &self,
        now: Timestamp,
        again_after: Duration,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<Referral>, ReferralStoreError>> + Send;

    /// Settles what a pending referral credits and the Stripe `customer` it is first for, once: the first amount and
    /// customer kept stand whatever a later call names, so that every try at Stripe under the referral's key sends the
    /// same. The referral as it then is, or `None` for one that is not there; one already credited is answered
    /// unchanged.
    fn settle_award(
        &self,
        id: &str,
        customer: &str,
        cents: u64,
        at: Timestamp,
    ) -> impl Future<Output = Result<Option<Referral>, ReferralStoreError>> + Send;

    /// Moves a pending referral's credit from the Stripe customer `from` to `to`, only if it is for `from` still: of
    /// two at once the first stands, and both are told it. `award_customer` stays. The referral as it then is, or
    /// `None` for one that is not there; one credited, or not settled yet, is answered unchanged.
    fn move_award(
        &self,
        id: &str,
        from: &str,
        to: &str,
    ) -> impl Future<Output = Result<Option<Referral>, ReferralStoreError>> + Send;

    /// Moves a pending referral to credited with Stripe's balance transaction id. `None` when it was already
    /// credited or missing.
    fn mark_credited(
        &self,
        id: &str,
        stripe_balance_tx: &str,
        at: Timestamp,
    ) -> impl Future<Output = Result<Option<Referral>, ReferralStoreError>> + Send;
}
