//! Whether Stripe sends Weft the events Weft acts on. A person sets the endpoint up by hand at Stripe, and an event left
//! out leaves no trace: without `invoice.paid`, nobody is credited for a referral. So a control plane that bills reads
//! Stripe's list of endpoints as it starts and again later, adds what its own endpoint does not send, and says in its log
//! what it found and did. A key that may not write is told what to set by hand. Nothing else waits for it or fails with
//! it.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use weft_application::StripeEndpoint;
use weft_ports::{BillingEvents, BillingEventsError};

use crate::billing::STRIPE_EVENTS;
use crate::state::{AppState, Stores};

/// How long after a check the next is.
pub const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// How long after a check that wrote, or may have: another control plane, or a person, may have written over it since
/// (decision 0261).
pub const AFTER_A_WRITE: Duration = Duration::from_secs(10 * 60);

type Found<'a> = Pin<Box<dyn Future<Output = Result<StripeEndpoint, BillingEventsError>> + Send + 'a>>;

/// The endpoints of the operator's account, behind one object-safe trait that can only list them and add what the one
/// at `url` lacks.
pub(crate) trait ListEndpoints: Send + Sync {
    fn check<'a>(&'a self, url: &'a str) -> Found<'a>;
}

impl<T: BillingEvents> ListEndpoints for T {
    fn check<'a>(&'a self, url: &'a str) -> Found<'a> {
        Box::pin(StripeEndpoint::check(self, url, &STRIPE_EVENTS))
    }
}

/// What a check has to say, and when the next one is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    /// What the log says of it: an `Err` for whatever a person has to see to, or that could not be checked.
    pub line: Result<String, String>,
    pub next: Duration,
}

/// One check. Nothing is asked, and nothing said, on a control plane that does not bill.
pub async fn pass<S: Stores>(state: &AppState<S>) -> Option<Checked> {
    let url = format!("{}/v1/webhooks/stripe", state.public_url);
    let found = state.stripe.as_ref()?.endpoints.check(&url).await;
    let next = match &found {
        Ok(StripeEndpoint::Added(_) | StripeEndpoint::NotAdded(_, BillingEventsError::Unreachable(_))) => {
            AFTER_A_WRITE
        }
        _ => EVERY,
    };
    let line = match found {
        Ok(found) => said(&found, &url),
        Err(error) => Err(format!(
            "could not check which events Stripe sends, and tries again in a day: {}",
            why(&error)
        )),
    };
    Some(Checked { line, next })
}

/// Checks until the process stops, saying in its log what each check found and did.
pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        let checked = pass(&state).await;
        match checked.as_ref().map(|checked| &checked.line) {
            Some(Ok(found)) => tracing::info!(%found, "checked the events Stripe sends"),
            Some(Err(error)) => tracing::warn!(%error, "the events Stripe sends need a look"),
            None => {}
        }
        tokio::time::sleep(checked.map_or(EVERY, |checked| checked.next)).await;
    }
}

fn said(found: &StripeEndpoint, url: &str) -> Result<String, String> {
    let all = STRIPE_EVENTS.join(", ");
    Err(match found {
        StripeEndpoint::SendsAll => {
            return Ok(format!("Stripe's webhook endpoint at {url} sends every event Weft acts on: {all}"));
        }
        StripeEndpoint::Added(events) => {
            return Ok(format!(
                "Stripe's webhook endpoint at {url} did not send {}, which Weft acts on: Weft added what was missing",
                events.join(", ")
            ));
        }
        StripeEndpoint::NotAdded(events, why) => not_added(&events.join(", "), why, url),
        StripeEndpoint::Disabled => format!(
            "Stripe's webhook endpoint at {url} is disabled, so Stripe tells Weft nothing: enable it in Stripe's \
             Dashboard, and have it send {all}"
        ),
        StripeEndpoint::Missing => format!(
            "Stripe has no webhook endpoint at {url}, so Stripe tells Weft nothing: make one there in Stripe's Dashboard \
             that sends {all}, and give Weft its signing secret (WEFT_STRIPE_WEBHOOK_SECRET)"
        ),
        StripeEndpoint::Several(how_many) => format!(
            "Stripe has {how_many} enabled webhook endpoints at {url}: keep the one whose signing secret Weft was given \
             (WEFT_STRIPE_WEBHOOK_SECRET), and delete the rest in Stripe's Dashboard"
        ),
    })
}

/// That `events` are missing, and what became of adding them: like [`why`], in Weft's words alone.
fn not_added(events: &str, why: &BillingEventsError, url: &str) -> String {
    let at = format!("Stripe's webhook endpoint at {url}");
    match why {
        BillingEventsError::NotAllowed => format!(
            "{at} does not send {events}, which Weft acts on, and the key in WEFT_STRIPE_SECRET_KEY may not add what is \
             missing: add it in Stripe's Dashboard, or give the key 'Webhook Endpoints, Event Destinations: Write' \
             there and Weft adds it"
        ),
        BillingEventsError::Unreachable(_) => format!(
            "{at} did not send {events}, which Weft acts on. Stripe could not be reached as Weft added what was missing, \
             so it is not known whether it was added: Weft looks again in ten minutes"
        ),
        BillingEventsError::Refused(_) | BillingEventsError::NotFound(_) => format!(
            "{at} does not send {events}, which Weft acts on. As Weft added what is missing, Stripe refused, or answered \
             what Weft does not know: add it in Stripe's Dashboard"
        ),
    }
}

/// Why Stripe's endpoints were not read, in Weft's words alone: what the error holds may be Stripe's, and Stripe shows
/// part of a key it refuses.
fn why(error: &BillingEventsError) -> &'static str {
    match error {
        BillingEventsError::NotAllowed => {
            "the key in WEFT_STRIPE_SECRET_KEY may not read webhook endpoints. Give it 'Webhook Endpoints, Event \
             Destinations: Read' in Stripe's Dashboard"
        }
        BillingEventsError::Unreachable(_) => "Stripe could not be reached",
        BillingEventsError::Refused(_) | BillingEventsError::NotFound(_) => {
            "Stripe refused, or answered what Weft does not know. See that the key in WEFT_STRIPE_SECRET_KEY is still \
             one of the account's"
        }
    }
}

#[cfg(test)]
#[path = "stripe_endpoint_tests.rs"]
mod tests;
