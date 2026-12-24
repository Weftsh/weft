//! The webhook endpoint that must send Weft its events, among those of the operator's account at Stripe (decision 0087).
//! A person makes it by hand there, and an event it does not send leaves no trace, so Weft adds what is missing
//! (`specs/tla/StripeEndpoint.tla`, decision 0261). Stripe only takes an endpoint's whole list of events, and somebody
//! else may change the list between the read and the write: what is written is all that was read and what is missing, and
//! a later check puts right what crossed it.

use weft_ports::{BillingEndpoint, BillingEvents, BillingEventsError, EVERY_EVENT};

/// What a check found at Weft's address, and did about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StripeEndpoint {
    /// One enabled endpoint, which sends every event Weft acts on.
    SendsAll,
    /// One enabled endpoint, which did not send these: they were added.
    Added(Vec<String>),
    /// One enabled endpoint, which did not send these, and why Stripe did not say that they were added.
    NotAdded(Vec<String>, BillingEventsError),
    /// An endpoint, but none that is enabled.
    Disabled,
    /// None: what an endpoint at another address sends never reaches Weft.
    Missing,
    /// This many enabled ones. Each signs with a secret of its own, and Weft was given one.
    Several(usize),
}

impl StripeEndpoint {
    /// Has the one enabled endpoint at exactly `url` send every event of `needed`. Nothing is written when it does, and
    /// never to any other endpoint. An error is why the endpoints could not be read.
    pub async fn check<E: BillingEvents>(
        stripe: &E,
        url: &str,
        needed: &[&str],
    ) -> Result<Self, BillingEventsError> {
        let endpoints = stripe.endpoints().await?;
        let one = match the_one(&endpoints, url) {
            Ok(one) => one,
            Err(found) => return Ok(found),
        };
        let sent = |event: &str| one.events.contains(EVERY_EVENT) || one.events.contains(event);
        let lacks: Vec<_> =
            needed.iter().filter(|event| !sent(event)).map(|&event| event.to_owned()).collect();
        if lacks.is_empty() {
            return Ok(Self::SendsAll);
        }
        let mut events = one.events.clone();
        events.extend(lacks.iter().cloned());
        Ok(match stripe.set_events(&one.id, &events).await {
            Ok(_) => Self::Added(lacks),
            Err(why) => Self::NotAdded(lacks, why),
        })
    }
}

/// The one enabled endpoint at exactly `url`, or what stands there instead.
fn the_one<'a>(endpoints: &'a [BillingEndpoint], url: &str) -> Result<&'a BillingEndpoint, StripeEndpoint> {
    let there: Vec<_> = endpoints.iter().filter(|endpoint| endpoint.url == url).collect();
    let enabled: Vec<_> = there.iter().filter(|endpoint| endpoint.enabled).collect();
    match enabled.as_slice() {
        [] if there.is_empty() => Err(StripeEndpoint::Missing),
        [] => Err(StripeEndpoint::Disabled),
        [one] => Ok(one),
        several => Err(StripeEndpoint::Several(several.len())),
    }
}

#[cfg(test)]
#[path = "stripe_endpoint_tests.rs"]
mod tests;
