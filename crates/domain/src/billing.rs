//! The hosted plan (decision 0087): $5 a month with two servers, $3 for each after, by the team's connected
//! servers; what Stripe's standing of a subscription means; and when a team may build or add a server.

use core::time::Duration;

use crate::ids::{ProjectId, TeamId};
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
    /// How many of `interval` each payment covers: $5.00 every 3 months is not the plan.
    pub interval_count: u64,
    /// Whether the quantity Weft sets is what is charged (`licensed`), rather than usage reported (`metered`).
    pub licensed: bool,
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
            interval_count: 1,
            licensed: true,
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
    /// What a subscription's `status` means (decision 0087). `None` for a status Stripe adds later: Weft cannot tell
    /// whether it is paid, so what it knew before stands, and no team that pays is refused by a word nobody read.
    pub fn from_stripe(status: &str) -> Option<Self> {
        match status {
            "active" | "trialing" => Some(Self::Active),
            "past_due" => Some(Self::PastDue),
            "incomplete" => Some(Self::Incomplete),
            "unpaid" | "paused" | "canceled" | "incomplete_expired" => Some(Self::Lapsed),
            _ => None,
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

/// Whether a subscription at `status` has ended at Stripe for good. Any other may still be paid (`unpaid`, `paused`), so
/// a new checkout cancels it first: a team never pays for two (`specs/tla/Checkout.tla`).
pub fn is_over(status: &str) -> bool {
    matches!(status, "canceled" | "incomplete_expired")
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

/// An app as the plan counts them: what a project serves of one branch, production's or a preview (decision 0087).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchApp {
    pub project: ProjectId,
    pub branch: String,
}

/// Whether a deploy of `app`, accepted already, goes on, by the apps the team has live now: while there are none, or as
/// a deploy of one of them. Any number may be accepted before the first is live, so each is judged again as its build
/// starts and as it goes live.
pub fn may_go_on(standing: PlanStanding, live: &[BranchApp], app: &BranchApp) -> Result<(), NeedsPlan> {
    if live.is_empty() || live.contains(app) { Ok(()) } else { may_build(standing, true) }
}

/// The most servers a team may hold while no plan is on, and why not one more. The store that keeps a new server counts
/// the team's against it in the same step, so servers added at once never pass it together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerCap {
    pub most: u64,
    pub why: NeedsPlan,
}

impl ServerCap {
    /// Whether a team that holds `servers` may have one more.
    pub const fn one_more(self, servers: u64) -> Result<(), NeedsPlan> {
        if servers < self.most { Ok(()) } else { Err(self.why) }
    }
}

/// What a team's servers are held to: the plan's two without a card, no more of them once a plan has lapsed, and any
/// number while it is on.
pub const fn server_cap(standing: PlanStanding) -> Option<ServerCap> {
    match standing {
        PlanStanding::Active | PlanStanding::PastDue => None,
        PlanStanding::Lapsed => Some(ServerCap { most: 0, why: NeedsPlan::Lapsed }),
        PlanStanding::None | PlanStanding::Incomplete => {
            Some(ServerCap { most: INCLUDED_SERVERS, why: NeedsPlan::ThirdServer })
        }
    }
}

/// How long a control plane has an event of Stripe's it took to handle before another may take it.
pub const STRIPE_EVENT_LEASE: Duration = Duration::from_secs(3 * 60);

/// How long handling one may take: less than its lease, so two control planes seldom handle one at once.
pub const STRIPE_EVENT_WITHIN: Duration = Duration::from_secs(150);

/// How long a handled event is kept, so that one delivered again is known: Stripe sends one again for three days by
/// itself, and for a month when the operator asks it to.
pub const STRIPE_EVENT_KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// What an event of Stripe's that Weft acts on is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripeObject {
    Session,
    Subscription,
    Invoice,
}

impl StripeObject {
    /// As Stripe writes it in an event's `object`, and as it is kept.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Session => "checkout.session",
            Self::Subscription => "subscription",
            Self::Invoice => "invoice",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Session, Self::Subscription, Self::Invoice].into_iter().find(|x| x.as_str() == s)
    }
}

/// How long after its try number `tries` failed an event is tried again: 5, 10, 20 … seconds, an hour at most. A lock
/// that was busy is free by then, and after an outage of Stripe's nobody waits much longer than it lasted.
pub fn stripe_retry_after(tries: u32) -> Duration {
    let seconds = 5u64 << tries.saturating_sub(1).min(10);
    Duration::from_secs(seconds.min(60 * 60))
}

#[cfg(test)]
#[path = "billing_tests.rs"]
mod tests;
