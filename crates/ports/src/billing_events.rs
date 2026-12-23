//! Which events Stripe sends, and where to (decision 0087): the webhook endpoints of the operator's account behind
//! `BillingEvents`. Apart from `BillingProvider`, as a key that takes payments may be one that may not do this.

use std::collections::BTreeSet;
use std::future::Future;

use crate::BillingError;

/// Among an endpoint's events, stands for every event there is.
pub const EVERY_EVENT: &str = "*";

/// Why Stripe's endpoints were not read, or one's events not set.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BillingEventsError {
    /// Stripe has nothing by that id.
    #[error("Stripe has no {0}")]
    NotFound(String),
    /// The operator's key may not do this. Stripe's own words are left out, as they can show part of the key.
    #[error("the Stripe key may not do this")]
    NotAllowed,
    /// Any other refusal.
    #[error("Stripe refused: {0}")]
    Refused(String),
    #[error("Stripe could not be reached: {0}")]
    Unreachable(String),
}

impl From<BillingError> for BillingEventsError {
    fn from(error: BillingError) -> Self {
        match error {
            BillingError::NotFound(what) => Self::NotFound(what),
            BillingError::Unreachable(why) => Self::Unreachable(why),
            BillingError::NoCustomer(why) | BillingError::Refused(why) => Self::Refused(why),
            BillingError::NotOurs(what) => Self::Refused(format!("{what} is not one Weft made")),
        }
    }
}

/// A webhook endpoint as Stripe holds it: an address it sends events to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BillingEndpoint {
    pub id: String,
    pub url: String,
    /// Whether Stripe sends to it at all.
    pub enabled: bool,
    /// The events it sends there, by name; `EVERY_EVENT` (`*`) stands for every event.
    pub events: BTreeSet<String>,
}

/// The webhook endpoints of the operator's Stripe account.
///
/// - `endpoints` lists every one, the operator's own for other things too.
/// - `set_events` sets the events of the one by `id` and answers it as it then is. The list given **replaces** the one
///   there: an event left out of it is sent no more. `EVERY_EVENT` (`*`) in it stands for every event. An empty one is
///   `Refused`: Stripe has no endpoint that sends nothing. The address, and whether it is enabled, stay as they were.
/// - Both are `NotAllowed` with a key that may not do it, apart from every other refusal.
pub trait BillingEvents: Send + Sync {
    fn endpoints(&self) -> impl Future<Output = Result<Vec<BillingEndpoint>, BillingEventsError>> + Send;

    fn set_events(
        &self,
        id: &str,
        events: &BTreeSet<String>,
    ) -> impl Future<Output = Result<BillingEndpoint, BillingEventsError>> + Send;
}
