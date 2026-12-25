//! Personal referral codes and attributed signups (decision 0198): one stable code per GitHub login, one
//! referral row per referred team, and a standing that moves from pending to credited when the referred team's
//! first paid Stripe invoice lands.

use crate::ids::TeamId;
use crate::time::Timestamp;
use crate::{GitHubLogin, LoginError, billing::BASE_CENTS};

/// Shortest referral code Weft issues.
pub const CODE_MIN: usize = 8;
/// Longest referral code Weft accepts (issued codes stay at 10).
pub const CODE_MAX: usize = 12;
/// Characters used when minting a code (no ambiguous `0`/`o`/`1`/`l`/`i`).
const CODE_ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
/// How many characters a newly minted code has.
pub const CODE_LEN: usize = 10;

/// Where a referral's reward stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferralStanding {
    /// Attributed; waiting for the referred team's first paid invoice.
    Pending,
    /// Stripe customer balance credited for the referrer.
    Credited,
}

impl ReferralStanding {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Credited => "credited",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(Self::Pending),
            "credited" => Some(Self::Credited),
            _ => None,
        }
    }
}

/// A person's stable referral code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferralCode {
    pub login: GitHubLogin,
    pub code: String,
    pub created_at: Timestamp,
}

/// One attributed signup: the referred team's first paid invoice may credit the referrer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Referral {
    pub id: String,
    pub referrer: GitHubLogin,
    pub referred_team: TeamId,
    pub referred_login: GitHubLogin,
    pub code: String,
    pub standing: ReferralStanding,
    /// What it credits the referrer: up to the plan's base month, and settled as the referred team's first invoice is
    /// paid at no more than that invoice collected (`credit_for`).
    pub amount_cents: u64,
    /// The Stripe customer its credit was settled for, the first it was sent for.
    pub award_customer: Option<String>,
    /// The Stripe customer its credit moved to, once Stripe had the one before it no more.
    pub award_moved_to: Option<String>,
    pub stripe_balance_tx: Option<String>,
    pub created_at: Timestamp,
    pub credited_at: Option<Timestamp>,
}

impl Referral {
    /// The Stripe customer its credit is for: the one it moved to, else the first. `None` until it is settled.
    pub fn credit_customer(&self) -> Option<&str> {
        self.award_moved_to.as_deref().or(self.award_customer.as_deref())
    }

    /// The idempotency key its credit is sent to Stripe under, as every release has sent it: the referral's id for the
    /// first customer, and one that names the customer as well for any after it, as Stripe takes a key again only for
    /// the customer it first came with.
    pub fn credit_key(&self) -> String {
        match &self.award_moved_to {
            Some(moved) if self.award_customer.as_ref() != Some(moved) => format!("{}-{moved}", self.id),
            _ => self.id.clone(),
        }
    }
}

/// Counts a person sees on the Referrals tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReferralStats {
    pub signed_up: u64,
    pub converted: u64,
    /// The whole months at the plan's base price that `earned_cents` comes to.
    pub free_months: u64,
    /// All that was credited.
    pub earned_cents: u64,
}

impl ReferralStats {
    pub fn from_referrals(referrals: &[Referral]) -> Self {
        let signed_up = referrals.len() as u64;
        let credited = || referrals.iter().filter(|r| r.standing == ReferralStanding::Credited);
        let earned_cents = credited().map(|r| r.amount_cents).sum();
        Self {
            signed_up,
            converted: credited().count() as u64,
            free_months: earned_cents / BASE_CENTS,
            earned_cents,
        }
    }
}

/// Why a string is not a referral code.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("'{0}' is not a referral code: {CODE_MIN} to {CODE_MAX} lowercase letters and digits")]
pub struct InvalidReferralCode(pub String);

/// Whether `value` is shaped like a referral code (not an HTTP referrer URL).
pub fn is_referral_code(value: &str) -> bool {
    let len = value.len();
    (CODE_MIN..=CODE_MAX).contains(&len)
        && value.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// Parse a referral code from attribution, or `None` when it is missing or not a code.
pub fn referral_code_of(value: Option<&str>) -> Option<Result<String, InvalidReferralCode>> {
    let value = value.map(str::trim).filter(|s| !s.is_empty())?;
    if is_referral_code(value) {
        Some(Ok(value.to_owned()))
    } else {
        Some(Err(InvalidReferralCode(value.to_owned())))
    }
}

/// Mint a code from raw token bytes (OS randomness or a test token).
pub fn mint_code(bytes: &[u8]) -> String {
    let alphabet = CODE_ALPHABET;
    let n = alphabet.len();
    let digit = |idx: usize| alphabet.get(idx % n).map_or('0', |b| char::from(*b));
    // Fold every byte: test tokens only differ at the end (`wbt_test_token_000001`).
    let mut mix = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        mix = mix.wrapping_mul(31).wrapping_add(usize::from(b).wrapping_add(i.wrapping_mul(17)));
    }
    let mut out = String::with_capacity(CODE_LEN);
    for i in 0..CODE_LEN {
        out.push(digit(mix.wrapping_add(i.wrapping_mul(131))));
        mix = mix.wrapping_mul(17).wrapping_add(i);
    }
    out
}

/// Whether attributing `referred` under `referrer`'s code would be a self-referral.
pub fn is_self_referral(referrer: &GitHubLogin, referred: &GitHubLogin) -> bool {
    referrer == referred
}

/// The most a converted referral credits: one month at the plan's base price.
pub const fn reward_cents() -> u64 {
    BASE_CENTS
}

/// What a referred team's paid invoice credits the referrer: what it collected, up to a month at the plan's base price,
/// so that no credit is more than what was paid.
pub fn credit_for(amount_paid: i64) -> u64 {
    u64::try_from(amount_paid).unwrap_or(0).min(reward_cents())
}

/// Parse a GitHub login used as a referrer or referred person.
pub fn login(value: &str) -> Result<GitHubLogin, LoginError> {
    GitHubLogin::parse(value)
}

/// Public share path for a code on weft.sh.
pub fn share_path(code: &str) -> String {
    format!("/r/{code}")
}

/// Full hosted share link.
pub fn share_link(code: &str) -> String {
    format!("https://weft.sh/r/{code}")
}

#[cfg(test)]
#[path = "referral_tests.rs"]
mod tests;
