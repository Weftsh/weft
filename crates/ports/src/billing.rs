//! Hosted billing (decision 0087): Stripe behind `BillingProvider`, and each team's billing, with its billing lock,
//! kept by `BillingStore`.

use std::collections::BTreeMap;
use std::future::Future;

use weft_domain::{PriceTiers, TeamBilling, TeamId, Timestamp};

/// Why Stripe did not do what was asked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BillingError {
    /// Stripe has nothing by that id.
    #[error("Stripe has no {0}")]
    NotFound(String),
    /// Stripe has it, but made for something else the operator sells in the same account: nothing of it is Weft's to
    /// follow or to judge.
    #[error("Stripe's {0} is not one Weft made")]
    NotOurs(String),
    /// Stripe has no such customer, in its own words: deleted there, or of another account. Apart from the rest, as the
    /// team it was kept for can go on with another.
    #[error("Stripe refused: {0}")]
    NoCustomer(String),
    /// Stripe answered with a refusal, in its own words; or, for a 401 or a 403, in Weft's, which say to turn to whoever
    /// runs the control plane: no text of Stripe's is in those.
    #[error("Stripe refused: {0}")]
    Refused(String),
    #[error("Stripe could not be reached: {0}")]
    Unreachable(String),
}

/// Where a checkout session stands at Stripe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckoutState {
    Open,
    /// Paid: it made its subscription. Stripe completes a session once at most.
    Complete,
    Expired,
}

/// A checkout session to make: the plan's price at `quantity`, for `team`, coming back to the dashboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCheckout {
    pub team: TeamId,
    pub price: String,
    pub quantity: u64,
    /// The team's customer from an earlier plan, so its cards and invoices stay in one place.
    pub customer: Option<String>,
    /// Optional Stripe promotion code to apply at checkout; only 100% off forever skips collecting a card.
    pub promo_code: Option<String>,
    pub success_url: String,
    pub cancel_url: String,
}

/// A checkout session as Stripe holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutSession {
    pub id: String,
    /// Where a person pays; Stripe gives none once the session is over.
    pub url: Option<String>,
    pub state: CheckoutState,
    /// The team it was made for (its `client_reference_id`).
    pub team: Option<TeamId>,
    pub subscription: Option<String>,
    pub customer: Option<String>,
}

/// A subscription as Stripe holds it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subscription {
    pub id: String,
    pub customer: String,
    /// Stripe's own word: `active`, `past_due`, `canceled`, ...
    pub status: String,
    /// The plan's item, whose quantity follows the team's servers; none only once the subscription is over.
    pub item: Option<String>,
    pub quantity: u64,
    pub period_end: Option<Timestamp>,
    pub ends_at_period_end: bool,
    /// The team it was made for (the `weft_team` metadata it was made with).
    pub team: Option<TeamId>,
    /// The discounts on it: the subscription's own, and its items'.
    pub discounts: Vec<weft_domain::Discount>,
}

/// A credit on a customer's balance as Stripe holds it: a transaction that lowered what the customer owes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceCredit {
    /// The balance transaction's id, as `credit_balance` answered it.
    pub id: String,
    pub cents: u64,
    /// What it was made with, if anything.
    pub description: Option<String>,
}

/// An invoice as Stripe holds it once it is paid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectedInvoice {
    pub id: String,
    /// The subscription it is for; none for one the operator made by hand.
    pub subscription: Option<String>,
    /// What was collected, in cents: 0 when a discount or the customer's balance covered all of it.
    pub cents: u64,
    pub paid_at: Timestamp,
}

/// Stripe, as hosted billing needs it.
///
/// - Each answer holds what Stripe said, never a stand-in for what it left out: one that lacks what Weft acts on is
///   `Refused` by the name of what was missing, so what was stored before stands.
/// - `price` reads a price's tiers, to check it is the plan.
/// - `takes_code` is `Refused` for a promotion code no checkout could be made with now, so that it can be told before
///   anything is done with it.
/// - `start_checkout` makes a checkout session in subscription mode; `checkout` reads one; `expire_checkout` ends one
///   nobody has paid at, so that nobody can, and answers it as it then is: `Complete` when it was paid first.
/// - `subscription` reads a subscription as it is now, `NotOurs` for one made for something else; `set_quantity` sets
///   its item's quantity, prorated, and answers the subscription as it then is; `cancel` ends it at once.
/// - `portal` makes a link to Stripe's customer portal for `customer`, coming back to `return_url`.
pub trait BillingProvider: Send + Sync {
    fn price(&self, id: &str) -> impl Future<Output = Result<PriceTiers, BillingError>> + Send;

    fn takes_code(&self, code: &str) -> impl Future<Output = Result<(), BillingError>> + Send;

    fn start_checkout(
        &self,
        checkout: &NewCheckout,
    ) -> impl Future<Output = Result<CheckoutSession, BillingError>> + Send;

    fn checkout(&self, id: &str) -> impl Future<Output = Result<CheckoutSession, BillingError>> + Send;

    fn expire_checkout(&self, id: &str)
    -> impl Future<Output = Result<CheckoutSession, BillingError>> + Send;

    fn subscription(&self, id: &str) -> impl Future<Output = Result<Subscription, BillingError>> + Send;

    fn set_quantity(
        &self,
        subscription: &str,
        item: &str,
        quantity: u64,
    ) -> impl Future<Output = Result<Subscription, BillingError>> + Send;

    fn cancel(&self, subscription: &str) -> impl Future<Output = Result<Subscription, BillingError>> + Send;

    fn portal(
        &self,
        customer: &str,
        return_url: &str,
    ) -> impl Future<Output = Result<String, BillingError>> + Send;

    /// Makes a Stripe customer for `team` (decision 0198), with `weft_team` metadata: the same one however often it is
    /// asked for, and another in the place of `gone`, one it was made before that Stripe has no more.
    fn make_customer(
        &self,
        team: &TeamId,
        gone: Option<&str>,
    ) -> impl Future<Output = Result<String, BillingError>> + Send;

    /// Credits `customer`'s balance by `cents` (negative amount at Stripe) with `idempotency_key` (decision 0197).
    fn credit_balance(
        &self,
        customer: &str,
        cents: u64,
        idempotency_key: &str,
        description: &str,
    ) -> impl Future<Output = Result<String, BillingError>> + Send;

    /// Every credit on `customer`'s balance, whoever made it; `NoCustomer` for one Stripe does not have, or no more.
    fn credits(
        &self,
        customer: &str,
    ) -> impl Future<Output = Result<Vec<BalanceCredit>, BillingError>> + Send;

    /// Every invoice `customer` has paid, whatever it was for, the one paid first at the front; `NoCustomer` for one
    /// Stripe does not have.
    fn paid_invoices(
        &self,
        customer: &str,
    ) -> impl Future<Output = Result<Vec<CollectedInvoice>, BillingError>> + Send;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BillingStoreError {
    #[error("billing is unavailable: {0}")]
    Unavailable(String),
    /// The team's billing lock was not to be had: as many wait for it as may, or this one waited as long as it may.
    #[error("this team's billing is busy: try again in a moment")]
    Busy,
}

/// How many may wait for one team's billing lock in a control plane, beside the one that holds it. Two or three are
/// what a team's own events and deploys come to at once; past these, whoever asks is told to ask again.
pub const MOST_WAIT_FOR_BILLING: usize = 8;

/// What each of some teams has: its billing, none, or why it could not be read.
pub type BillingOfEach = BTreeMap<TeamId, Result<Option<TeamBilling>, BillingStoreError>>;

/// Each team's billing, by team (decision 0041: another team's is never read or written).
///
/// - `billing` reads a team's, if it has any; `billings` every team's that has a subscription, for the pass that
///   keeps each quantity to its servers.
/// - `billings_of` answers for each of many teams what `billing` does, and for no other team. One that does not read back is
///   that team's own failure, never "none", as which a lapsed plan would let its team have two servers, and costs no other
///   team its answer.
/// - `save_billing` keeps a team's, replacing what it kept before, for a caller that holds the team's billing lock and
///   read what it changes under it; another team's lock is refused.
/// - `lock_billing` takes the team's billing lock, waiting while another holds it, until `unlock_billing` gives it
///   back: a webhook's read and store, a checkout, and a quantity set each happen under it
///   (`specs/tla/PlanStanding.tla`, `specs/tla/Checkout.tla`). A lock that is dropped is given back too, soon
///   after; one whose holder is gone is not kept. `MOST_WAIT_FOR_BILLING` may wait at once, and the next is told
///   `Busy` at once, having changed nothing.
/// - `lock_billing_for_a_deploy` takes the same lock for a deploy to be judged and go live under. Its holder asks the
///   stores alone, and never Stripe, so however many teams' locks are held while Stripe answers slowly, one of a team
///   whose lock is free is had at once.
pub trait BillingStore: Send + Sync {
    /// The team's billing lock while it is held.
    type BillingLock: Send + Sync;

    fn billing(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Option<TeamBilling>, BillingStoreError>> + Send;

    fn billings(&self) -> impl Future<Output = Result<Vec<TeamBilling>, BillingStoreError>> + Send;

    /// This reads each team's `billing`; a store that can answer in one read does so instead, and fails as a whole where
    /// that read does.
    fn billings_of(
        &self,
        teams: &[TeamId],
    ) -> impl Future<Output = Result<BillingOfEach, BillingStoreError>> + Send {
        async move {
            let mut each = BillingOfEach::new();
            for team in teams {
                each.insert(team.clone(), self.billing(team).await);
            }
            Ok(each)
        }
    }

    /// The team whose Stripe customer is `customer`, if any (decision 0197: `invoice.paid` looks the team up).
    fn billing_for_customer(
        &self,
        customer: &str,
    ) -> impl Future<Output = Result<Option<TeamBilling>, BillingStoreError>> + Send;

    fn save_billing(
        &self,
        lock: &Self::BillingLock,
        billing: &TeamBilling,
    ) -> impl Future<Output = Result<(), BillingStoreError>> + Send;

    fn lock_billing(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Self::BillingLock, BillingStoreError>> + Send;

    fn lock_billing_for_a_deploy(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Self::BillingLock, BillingStoreError>> + Send;

    fn unlock_billing(&self, lock: Self::BillingLock) -> impl Future<Output = ()> + Send;
}
