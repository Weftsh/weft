//! Referral codes and stats on the wire (decision 0198).

use serde::{Deserialize, Serialize};

/// `referrals.show`'s answer: the person's code, share link, and counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ReferralView {
    /// The person's stable referral code.
    pub code: String,
    /// `https://weft.sh/r/<code>`.
    pub link: String,
    /// Signups attributed to this code.
    pub signed_up: u64,
    /// Those whose first paid invoice credited this person.
    pub converted: u64,
    /// Whole months at the plan's base price that the credit earned comes to.
    pub free_months: u64,
    /// The credit earned, in cents: for each converted referral what their first paid invoice collected, up to one
    /// month at the plan's base price.
    #[serde(default)]
    pub earned_cents: u64,
}
