//! `FakeStripe`'s webhook endpoints, set up by a test as an operator does in Stripe's dashboard.

use std::collections::BTreeSet;

use weft_ports::{BillingEndpoint, BillingEvents, BillingEventsError};

use crate::{FakeStripe, lock};

/// What the operator's key may do with webhook endpoints: writing includes reading.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EndpointKey {
    #[default]
    Writes,
    Reads,
    Neither,
}

#[derive(Debug, Default)]
pub(crate) struct Endpoints {
    all: Vec<BillingEndpoint>,
    key: EndpointKey,
    out_of_reach: bool,
    writes_out_of_reach: bool,
    asked: Vec<(String, BTreeSet<String>)>,
}

impl Endpoints {
    fn answers(&self, allowed: bool, out_of_reach: bool) -> Result<(), BillingEventsError> {
        if out_of_reach {
            return Err(BillingEventsError::Unreachable("connection refused".to_owned()));
        }
        if allowed { Ok(()) } else { Err(BillingEventsError::NotAllowed) }
    }
}

impl FakeStripe {
    /// The operator makes a webhook endpoint at `url` that sends `events`: its id.
    pub fn make_endpoint(&self, url: &str, enabled: bool, events: &BTreeSet<String>) -> String {
        let all = &mut lock(&self.0).endpoints.all;
        let id = format!("we_test_{}", all.len() + 1);
        all.push(BillingEndpoint { id: id.clone(), url: url.to_owned(), enabled, events: events.clone() });
        id
    }

    /// What the key may do with webhook endpoints from now on.
    pub fn endpoint_key(&self, key: EndpointKey) {
        lock(&self.0).endpoints.key = key;
    }

    /// Whether Stripe cannot be reached from now on, when it is asked for or about webhook endpoints.
    pub fn endpoints_out_of_reach(&self, out: bool) {
        lock(&self.0).endpoints.out_of_reach = out;
    }

    /// Whether Stripe cannot be reached from now on when it is asked to set an endpoint's events, while it still lists
    /// them: it stopped answering in between.
    pub fn endpoint_writes_out_of_reach(&self, out: bool) {
        lock(&self.0).endpoints.writes_out_of_reach = out;
    }

    /// Every write of an endpoint's events that was asked for, refused ones too, oldest first: its id and the events.
    pub fn events_asked_for(&self) -> Vec<(String, BTreeSet<String>)> {
        lock(&self.0).endpoints.asked.clone()
    }
}

impl BillingEvents for FakeStripe {
    async fn endpoints(&self) -> Result<Vec<BillingEndpoint>, BillingEventsError> {
        let held = &lock(&self.0).endpoints;
        held.answers(held.key != EndpointKey::Neither, held.out_of_reach)?;
        Ok(held.all.clone())
    }

    async fn set_events(
        &self,
        id: &str,
        events: &BTreeSet<String>,
    ) -> Result<BillingEndpoint, BillingEventsError> {
        let held = &mut lock(&self.0).endpoints;
        held.asked.push((id.to_owned(), events.clone()));
        if events.is_empty() {
            return Err(BillingEventsError::Refused("an endpoint sends one event at least".to_owned()));
        }
        held.answers(held.key == EndpointKey::Writes, held.out_of_reach || held.writes_out_of_reach)?;
        let found = held.all.iter_mut().find(|endpoint| endpoint.id == id);
        let found = found.ok_or_else(|| BillingEventsError::NotFound(format!("webhook endpoint {id}")))?;
        found.events.clone_from(events);
        Ok(found.clone())
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::billing_events::{EndpointsHost, events};
    use weft_testkit::block_on;

    use super::*;

    impl EndpointsHost for FakeStripe {
        fn make_endpoint(&self, url: &str, enabled: bool, events: &BTreeSet<String>) -> String {
            FakeStripe::make_endpoint(self, url, enabled, events)
        }
    }

    weft_testkit::billing_events_contract!((FakeStripe::default(), ()));

    #[test]
    fn answers_as_the_test_set_it_up_and_keeps_every_write_it_was_asked_for() {
        let stripe = FakeStripe::default();
        let id = stripe.make_endpoint("https://weft.test/v1/webhooks/stripe", true, &events(&["*"]));
        let paid = events(&["invoice.paid"]);
        let both = || (block_on(stripe.endpoints()).err(), block_on(stripe.set_events(&id, &paid)).err());
        stripe.endpoint_key(EndpointKey::Reads);
        assert_eq!(both(), (None, Some(BillingEventsError::NotAllowed)));
        stripe.endpoint_key(EndpointKey::Neither);
        assert_eq!(both(), (Some(BillingEventsError::NotAllowed), Some(BillingEventsError::NotAllowed)));
        stripe.endpoint_key(EndpointKey::Writes);
        stripe.endpoints_out_of_reach(true);
        let (read, written) = both();
        assert!(matches!(read, Some(BillingEventsError::Unreachable(_))), "{read:?}");
        assert_eq!(written, read);
        stripe.endpoints_out_of_reach(false);
        stripe.endpoint_writes_out_of_reach(true);
        assert_eq!(both(), (None, written));
        stripe.endpoint_writes_out_of_reach(false);
        assert_eq!(block_on(stripe.endpoints()).unwrap()[0].events, events(&["*"]), "nothing was written");
        assert_eq!(both(), (None, None));
        assert_eq!(stripe.events_asked_for(), vec![(id.clone(), paid.clone()); 5]);
    }
}
