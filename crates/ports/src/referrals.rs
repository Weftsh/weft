//! Referral codes and attributed signups (decision 0198).

use std::future::Future;

use weft_domain::{GitHubLogin, Referral, ReferralCode, TeamId};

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
/// - `referral_for_team` / `referrals_of` / `settle_award` / `credit_to` / `mark_credited` hold the reward and its
///   standing (`specs/tla/ReferralCredit.tla`).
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

    /// Settles what a pending referral credits, once: the first amount kept stands whatever a later call names, so that
    /// every try at Stripe under the referral's key sends the same. The referral as it then is, or `None` for one that
    /// is not there; one already credited is answered unchanged.
    fn settle_award(
        &self,
        id: &str,
        cents: u64,
        at: weft_domain::Timestamp,
    ) -> impl Future<Output = Result<Option<Referral>, ReferralStoreError>> + Send;

    /// Keeps which Stripe customer a pending referral's credit is asked for, before it is asked, so that whoever tries
    /// again looks where it may have been given: the first customer kept stands, whomever the referrer is billed as by
    /// then, unless it is `gone`, one Stripe has no more. The customer kept, or `None` for a referral that is not there
    /// or credited already.
    fn credit_to(
        &self,
        id: &str,
        customer: &str,
        gone: Option<&str>,
    ) -> impl Future<Output = Result<Option<String>, ReferralStoreError>> + Send;

    /// Moves a pending referral to credited with Stripe's balance transaction id. `None` when it was already
    /// credited or missing.
    fn mark_credited(
        &self,
        id: &str,
        stripe_balance_tx: &str,
        at: weft_domain::Timestamp,
    ) -> impl Future<Output = Result<Option<Referral>, ReferralStoreError>> + Send;
}
