//! `BillingEvents` over Stripe's webhook endpoints. A key that may not read or write them is told apart by the `403`
//! Stripe answers, and what Stripe says of a key is never repeated: it can show part of it.

use std::collections::BTreeSet;

use serde_json::Value;
use weft_ports::{BillingEndpoint, BillingEvents, BillingEventsError};

use super::api::{Api, Call, every};
use super::{Stripe, read, segment};

const PATH: &str = "/v1/webhook_endpoints";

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
    const WHAT: &str = "webhook endpoints";
    every(
        WHAT,
        |endpoint: &BillingEndpoint| &endpoint.id,
        |query| Ok(read::page(&call(api, Call::Get(query), PATH, WHAT)?, WHAT, read::endpoint)?),
    )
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
