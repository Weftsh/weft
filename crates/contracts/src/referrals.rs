//! Referral codes and stats on the wire (decision 0197).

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
    /// Those whose first paid invoice credited a free month.
    pub converted: u64,
    /// Free months earned (one per converted referral).
    pub free_months: u64,
}
