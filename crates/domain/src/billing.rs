//! The hosted plan (decision 0087): $5 a month with two servers, $3 for each after, by the team's connected
//! servers; what Stripe's standing of a subscription means; and when a team may build or add a server.

use crate::ids::TeamId;
use crate::price::MonthlyPrice;
use crate::time::Timestamp;

/// Servers the plan's base price includes.
pub const INCLUDED_SERVERS: u64 = 2;
/// The base price a month, in cents.
pub const BASE_CENTS: u64 = 500;
/// Each server after the included ones, a month, in cents.
pub const PER_SERVER_CENTS: u64 = 300;
/// The plan's currency.
pub const CURRENCY: &str = "USD";

/// What a month costs with `servers` connected.
pub fn monthly(servers: u64) -> MonthlyPrice {
    let extra = servers.saturating_sub(INCLUDED_SERVERS).saturating_mul(PER_SERVER_CENTS);
    MonthlyPrice { cents: BASE_CENTS.saturating_add(extra), currency: CURRENCY.to_owned() }
}

/// The subscription item's quantity with `servers` connected: at least one, since the base is paid with none.
pub const fn quantity(servers: u64) -> u64 {
    if servers == 0 { 1 } else { servers }
}

/// One graduated tier of a Stripe price: units up to `up_to` (the rest when `None`), a flat amount for reaching
/// it, and an amount for each unit in it, in cents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tier {
    pub up_to: Option<u64>,
    pub flat_cents: u64,
    pub unit_cents: u64,
}

/// A recurring price as Stripe holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriceTiers {
    /// Lower case, as Stripe writes it: `usd`.
    pub currency: String,
    /// `month`, `year`.
    pub interval: String,
    /// Whether each tier's units are charged at that tier's amounts (`graduated`) rather than all at one.
    pub graduated: bool,
    pub tiers: Vec<Tier>,
}

impl PriceTiers {
    /// The plan as the operator makes it in Stripe.
    pub fn plan() -> Self {
        Self {
            currency: CURRENCY.to_ascii_lowercase(),
            interval: "month".to_owned(),
            graduated: true,
            tiers: vec![
                Tier { up_to: Some(INCLUDED_SERVERS), flat_cents: BASE_CENTS, unit_cents: 0 },
                Tier { up_to: None, flat_cents: 0, unit_cents: PER_SERVER_CENTS },
            ],
        }
    }

    /// Whether this price charges what Weft shows: the plan, and nothing else.
    pub fn is_the_plan(&self) -> bool {
        let mut ours = self.clone();
        ours.currency.make_ascii_lowercase();
        ours == Self::plan()
    }
}

/// Where a team's plan stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlanStanding {
    /// No subscription yet.
    None,
    /// Checked out, its first payment not made yet.
    Incomplete,
    Active,
    /// On, while Stripe tries a declined card again.
    PastDue,
    /// Ended or unpaid: new builds and servers wait for a card.
    Lapsed,
}

impl PlanStanding {
    /// What a subscription's `status` means (decision 0087). A status Stripe adds later reads as lapsed until
    /// Weft knows it, so nothing is built on a plan Weft cannot tell is paid.
    pub fn from_stripe(status: &str) -> Self {
        match status {
            "active" | "trialing" => Self::Active,
            "past_due" => Self::PastDue,
            "incomplete" => Self::Incomplete,
            _ => Self::Lapsed,
        }
    }

    /// Whether the plan is on: builds and servers go ahead.
    pub const fn is_on(self) -> bool {
        matches!(self, Self::Active | Self::PastDue)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Incomplete => "incomplete",
            Self::Active => "active",
            Self::PastDue => "past_due",
            Self::Lapsed => "lapsed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::None, Self::Incomplete, Self::Active, Self::PastDue, Self::Lapsed]
            .into_iter()
            .find(|x| x.as_str() == s)
    }
}

/// A plan lapsed `unpaid` or `paused` comes back when it is paid, so a new checkout cancels it first: a team never
/// pays for two (`specs/tla/Checkout.tla`).
pub fn comes_back_when_paid(status: &str) -> bool {
    matches!(status, "unpaid" | "paused")
}

/// A team's billing as the control plane keeps it: Stripe's ids, the standing it last read, and the checkout
/// session it gave last. No card, address or invoice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamBilling {
    pub team: TeamId,
    pub customer: Option<String>,
    pub subscription: Option<String>,
    /// The subscription's one item, whose quantity follows the team's servers.
    pub item: Option<String>,
    pub standing: PlanStanding,
    pub quantity: u64,
    pub period_end: Option<Timestamp>,
    /// Set to cancel when the period ends.
    pub ends_at_period_end: bool,
    pub checkout: Option<String>,
    /// The discounts Stripe last said the subscription has, as read: what a month costs is the list price less
    /// these (`discount::discounted`).
    pub discounts: Vec<crate::discount::Discount>,
}

impl TeamBilling {
    /// A team with nothing at Stripe yet.
    pub fn new(team: TeamId) -> Self {
        Self {
            team,
            customer: None,
            subscription: None,
            item: None,
            standing: PlanStanding::None,
            quantity: 0,
            period_end: None,
            ends_at_period_end: false,
            checkout: None,
            discounts: Vec::new(),
        }
    }
}

/// Why a team needs the plan for what it asked (decision 0087).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NeedsPlan {
    #[error(
        "Your first app is live. Add a card to keep deploying: $5 a month with 2 servers (weft billing checkout)"
    )]
    FirstAppLive,
    #[error(
        "A third server needs a plan: $5 a month with 2 servers, $3 for each after (weft billing checkout)"
    )]
    ThirdServer,
    #[error("Your plan has lapsed: new deploys and servers wait for a card (weft billing checkout)")]
    Lapsed,
}

/// Whether a team may start a new build: no card until its first app is live.
pub const fn may_build(standing: PlanStanding, first_app_live: bool) -> Result<(), NeedsPlan> {
    match standing {
        PlanStanding::Lapsed => Err(NeedsPlan::Lapsed),
        PlanStanding::None | PlanStanding::Incomplete if first_app_live => Err(NeedsPlan::FirstAppLive),
        _ => Ok(()),
    }
}

/// Whether a team with `servers` connected may add one more: the plan's two without a card.
pub const fn may_add_server(standing: PlanStanding, servers: u64) -> Result<(), NeedsPlan> {
    match standing {
        PlanStanding::Lapsed => Err(NeedsPlan::Lapsed),
        PlanStanding::None | PlanStanding::Incomplete if servers >= INCLUDED_SERVERS => {
            Err(NeedsPlan::ThirdServer)
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "billing_tests.rs"]
mod tests;
