//! What Stripe's own list of webhook endpoints says of the one that must send Weft its events (decision 0087). A person
//! sets that endpoint up by hand at Stripe, and an event it does not send leaves no trace.

use weft_ports::{BillingEndpoint, EVERY_EVENT};

/// What stands at Weft's address among the endpoints of the operator's account at Stripe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StripeEndpoint {
    /// One enabled endpoint, which sends every event Weft acts on.
    SendsAll,
    /// One enabled endpoint, which does not send these.
    Lacks(Vec<String>),
    /// An endpoint, but none that is enabled.
    Disabled,
    /// None: what an endpoint at another address sends never reaches Weft.
    Missing,
    /// This many enabled ones. Each signs with a secret of its own, and Weft was given one.
    Several(usize),
}

impl StripeEndpoint {
    /// Looks among `endpoints` for the one at exactly `url` that sends every event of `needed`.
    #[must_use]
    pub fn among(endpoints: &[BillingEndpoint], url: &str, needed: &[&str]) -> Self {
        let there: Vec<_> = endpoints.iter().filter(|endpoint| endpoint.url == url).collect();
        let enabled: Vec<_> = there.iter().filter(|endpoint| endpoint.enabled).collect();
        let one = match enabled.as_slice() {
            [] if there.is_empty() => return Self::Missing,
            [] => return Self::Disabled,
            [one] => one,
            several => return Self::Several(several.len()),
        };
        let sent = |event: &str| one.events.contains(EVERY_EVENT) || one.events.contains(event);
        let lacks: Vec<_> =
            needed.iter().filter(|event| !sent(event)).map(|&event| event.to_owned()).collect();
        if lacks.is_empty() { Self::SendsAll } else { Self::Lacks(lacks) }
    }
}

#[cfg(test)]
#[path = "stripe_endpoint_tests.rs"]
mod tests;
