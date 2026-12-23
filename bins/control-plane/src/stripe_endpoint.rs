//! Whether Stripe sends Weft the events Weft acts on. A person sets the endpoint up by hand at Stripe, and an event left
//! out leaves no trace: without `invoice.paid`, nobody is credited for a referral. So a control plane that bills reads
//! Stripe's list of endpoints as it starts, and once a day after, and says in its log what it found. It changes nothing
//! at Stripe, and nothing else waits for it or fails with it.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use weft_application::StripeEndpoint;
use weft_ports::{BillingEndpoint, BillingEvents, BillingEventsError};

use crate::billing::STRIPE_EVENTS;
use crate::state::{AppState, Stores};

/// How long after one check the next is, however the one before went.
pub const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

type Listed<'a> = Pin<Box<dyn Future<Output = Result<Vec<BillingEndpoint>, BillingEventsError>> + Send + 'a>>;

/// The endpoints of the operator's account, behind one object-safe trait that can only read them.
pub(crate) trait ListEndpoints: Send + Sync {
    fn listed(&self) -> Listed<'_>;
}

impl<T: BillingEvents> ListEndpoints for T {
    fn listed(&self) -> Listed<'_> {
        Box::pin(self.endpoints())
    }
}

/// One check, as the line for the log. Nothing is asked, and nothing said, on a control plane that does not bill.
pub async fn pass<S: Stores>(state: &AppState<S>) -> Option<String> {
    let listed = state.stripe.as_ref()?.endpoints.listed().await;
    let url = format!("{}/v1/webhooks/stripe", state.public_url);
    Some(match listed {
        Ok(endpoints) => said(&StripeEndpoint::among(&endpoints, &url, &STRIPE_EVENTS), &url),
        Err(error) => {
            format!("could not check which events Stripe sends, and tries again in a day: {}", why(&error))
        }
    })
}

/// Runs a check every [`EVERY`] until the process stops, saying in its log what each found.
pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        if let Some(line) = pass(&state).await {
            eprintln!("{line}");
        }
        tokio::time::sleep(EVERY).await;
    }
}

fn said(found: &StripeEndpoint, url: &str) -> String {
    let all = STRIPE_EVENTS.join(", ");
    match found {
        StripeEndpoint::SendsAll => {
            format!("Stripe's webhook endpoint at {url} sends every event Weft acts on: {all}")
        }
        StripeEndpoint::Lacks(events) => format!(
            "Stripe's webhook endpoint at {url} does not send {}, which Weft acts on: add what is missing to it in \
             Stripe's Dashboard",
            events.join(", ")
        ),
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
