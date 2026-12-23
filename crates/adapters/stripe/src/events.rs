//! `BillingEvents` over Stripe's webhook endpoints. A key that may not read or write them is told apart by the `403`
//! Stripe answers, and what Stripe says of a key is never repeated: it can show part of it.

use std::collections::BTreeSet;

use serde_json::Value;
use weft_ports::{BillingEndpoint, BillingEvents, BillingEventsError, MOST_PAGES};

use super::api::{Api, Call};
use super::{Stripe, read, segment};

const PATH: &str = "/v1/webhook_endpoints";

/// The most Stripe lists on one page.
const PAGE: &str = "100";

fn call(api: &Api, call: Call<'_>, path: &str, what: &str) -> Result<Value, BillingEventsError> {
    let answer = api.send(call, path)?;
    match answer.status {
        401 => Err(BillingEventsError::Refused("it does not know the key".to_owned())),
        403 if answer.is_stripes_error() => Err(BillingEventsError::NotAllowed),
        403 => Err(BillingEventsError::Unreachable("403 from something that is not Stripe".to_owned())),
        _ => Ok(answer.read(what)?),
    }
}

fn every_endpoint(api: &Api) -> Result<Vec<BillingEndpoint>, BillingEventsError> {
    let mut all: Vec<BillingEndpoint> = Vec::new();
    for _ in 0..MOST_PAGES {
        let mut query = vec![("limit", PAGE)];
        query.extend(all.last().map(|last| ("starting_after", last.id.as_str())));
        let (page, more) = read::endpoints(&call(api, Call::Get(&query), PATH, "webhook endpoints")?)?;
        all.extend(page);
        if !more {
            return Ok(all);
        }
    }
    Err(BillingEventsError::Refused(format!("it listed more than {MOST_PAGES} pages of webhook endpoints")))
}

impl BillingEvents for Stripe {
    async fn endpoints(&self) -> Result<Vec<BillingEndpoint>, BillingEventsError> {
        self.call(every_endpoint).await
    }

    /// No events would be a form without the field, which Stripe answers as done and changes nothing for.
    async fn set_events(
        &self,
        id: &str,
        events: &BTreeSet<String>,
    ) -> Result<BillingEndpoint, BillingEventsError> {
        if events.is_empty() {
            return Err(BillingEventsError::Refused("an endpoint sends one event at least".to_owned()));
        }
        let path = format!("{PATH}/{}", segment(id)?);
        let what = format!("webhook endpoint {id}");
        let events: Vec<_> = events
            .iter()
            .enumerate()
            .map(|(i, event)| (format!("enabled_events[{i}]"), event.clone()))
            .collect();
        self.call(move |api| {
            let form: Vec<_> = events.iter().map(|(field, event)| (field.as_str(), event.as_str())).collect();
            Ok(read::endpoint(&call(api, Call::Post(&form), &path, &what)?)?)
        })
        .await
    }
}
