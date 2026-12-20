//! The hosted plan on the wire (decision 0087).

use serde::{Deserialize, Serialize};

/// `billing.show`'s answer: whether this control plane bills, and where the team's plan stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BillingView {
    /// Whether this control plane bills at all: a self-hosted one never does, and then nothing else is set.
    pub bills: bool,
    /// What `weft billing` says, in a line: `on: 1 server, $5.00 a month`, or with a discount on the subscription,
    /// `on: 2 servers, $1.00 a month (80% off forever)`.
    pub says: String,
    /// `none`, `incomplete`, `active`, `past_due` or `lapsed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standing: Option<String>,
    /// The team's connected servers: what the plan's quantity follows.
    #[serde(default)]
    pub servers: u64,
    /// What a month costs at that count, in cents, after the discounts on the subscription that still run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_cents: Option<u64>,
    /// `USD`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// When the period paid for ends, in milliseconds since the epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_end: Option<u64>,
    /// Whether the plan ends then rather than renewing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ends_at_period_end: bool,
    /// Whether a new deploy goes ahead now.
    pub may_deploy: bool,
    /// Why not, when it does not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_not: Option<String>,
}

/// `billing.checkout`'s answer: a Stripe Checkout link to pay at, or that the plan is on already (a session paid
/// before Weft heard of it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CheckoutLink {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Set when the plan is on, and there is nothing to pay.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on: bool,
}

/// `billing.portal`'s answer: a link to Stripe's customer portal, where a person changes the card, reads invoices
/// and cancels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PortalLink {
    pub url: String,
}
