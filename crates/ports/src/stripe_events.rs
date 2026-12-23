//! Stripe's events as they are kept from the moment its webhook brings one until it is handled (decision 0087,
//! `specs/tla/PlanStanding.tla`).

use std::future::Future;
use std::time::Duration;

use weft_domain::Timestamp;
use weft_domain::billing::StripeObject;

use crate::BillingStoreError;

/// What Weft keeps of an event: enough to ask Stripe how things stand now, and never the event's own copy of that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripeEvent {
    /// Stripe's id of it: the same however often it is delivered.
    pub id: String,
    /// Stripe's word for what happened: `customer.subscription.updated`.
    pub kind: String,
    pub about: StripeObject,
    /// The id of what it is about.
    pub object: String,
    /// On an invoice: the subscription it is for.
    pub subscription: Option<String>,
    /// On an invoice: the customer who was charged.
    pub customer: Option<String>,
    /// On an invoice: the cents it collected.
    pub amount_paid: i64,
}

/// An event taken to be handled, for the `tries`th time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenEvent {
    pub event: StripeEvent,
    pub tries: u32,
}

/// The events Stripe's webhook brought: each is kept before Stripe is told that it arrived, as Stripe sends it no more
/// then, and stays until it is handled.
///
/// - `keep_event` keeps one, due at once, and answers whether it was new: one kept before, handled or not, is left as it
///   is.
/// - `take_event` hands out the event longest due at `now`, no other call having it until `lease` is over: a control
///   plane that stops on the way leaves it to the next. While one about an object is out, no other about the same is
///   handed out, so what holds up one subscription takes one place of those that handle events, and not all of them.
/// - `settle_event` notes it as handled at `now`, never to be handed out again, and forgets those handled longer ago
///   than `STRIPE_EVENT_KEPT`.
/// - `put_off_event` gives back one that could not be handled, due again at `due`; nothing changes when another took it
///   since, or it was handled.
pub trait StripeEventStore: Send + Sync {
    fn keep_event(
        &self,
        event: &StripeEvent,
        now: Timestamp,
    ) -> impl Future<Output = Result<bool, BillingStoreError>> + Send;

    fn take_event(
        &self,
        now: Timestamp,
        lease: Duration,
    ) -> impl Future<Output = Result<Option<TakenEvent>, BillingStoreError>> + Send;

    fn settle_event(
        &self,
        id: &str,
        now: Timestamp,
    ) -> impl Future<Output = Result<(), BillingStoreError>> + Send;

    fn put_off_event(
        &self,
        taken: &TakenEvent,
        due: Timestamp,
    ) -> impl Future<Output = Result<(), BillingStoreError>> + Send;
}
