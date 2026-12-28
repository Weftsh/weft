//! Outbound Standard Webhooks: subscriptions and the delivery outbox (decision 0209).

use std::future::Future;
use std::time::Duration;

use weft_domain::{
    TeamId, Timestamp, WebhookChange, WebhookDelivery, WebhookDeliveryEnd, WebhookEndpoint,
    WebhookEndpointId, WebhookEventType,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WebhookStoreError {
    #[error("the webhook store is unavailable: {0}")]
    Unavailable(String),
}

/// One event as every endpoint that hears of it is sent it: `msg_id` is its `webhook-id`, `payload` its body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebhookMessage<'a> {
    pub event: WebhookEventType,
    pub msg_id: &'a str,
    pub payload: &'a str,
    pub due: Timestamp,
}

/// What became of a message asked to be queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebhookQueued {
    /// Queued, as this delivery.
    Queued(i64),
    /// The endpoint has this message already, sent or waiting.
    Already,
    /// As many as may wait for the endpoint already do: this one is not kept.
    Full,
    /// The endpoint was removed.
    Gone,
}

/// Subscriptions a team names, and the outbox of deliveries to them.
///
/// - `create` keeps an endpoint, and answers `false`, keeping nothing, for a team that holds `MOST_WEBHOOKS`, however
///   many are made at once.
/// - `change` writes the fields the change names and no others, so that two changes at once both land; it answers what
///   the endpoint now is, or `None` for one that is not the team's.
/// - `delete` removes the endpoint and every delivery to it.
/// - `enqueue` writes one delivery of the message, once for each `msg_id`, unless `most` wait for the endpoint already;
///   two at once never pass either.
/// - `left_out` keeps that an event of `at` was not queued for the endpoint, which had no room: the latest such time,
///   whatever order they are told in. It writes nothing else of the endpoint, and nothing for one that is not the
///   team's.
/// - `claim` hands out up to `limit` deliveries due at `now`, every team's oldest before any team's second, each
///   leased until `now + lease` with `tries` counting the claim. One that cannot be read holds up no other.
/// - `end` records the claim's outcome only while the store still holds that claim's try count.
/// - `missing` reads at once, for what happened to many teams, which of each one's own endpoints `listening` names and
///   hold no delivery of its message, whatever became of one they do hold. Each comes with the place in `told` of what
///   it misses, in the order of `told`. `enqueue` still decides (`specs/tla/OutageEvents.tla`).
/// - `deliveries` lists recent rows for an endpoint, newest first, for inspection.
///
/// No list fails for one row a release cannot read: that row is left out of it. An endpoint's address is read as it was
/// kept (`WebhookUrl::kept`), so that asking more of one a person names loses no team a webhook it has.
pub trait WebhookStore: Send + Sync {
    fn create(
        &self,
        endpoint: &WebhookEndpoint,
    ) -> impl Future<Output = Result<bool, WebhookStoreError>> + Send;

    fn get(
        &self,
        team: &TeamId,
        id: &WebhookEndpointId,
    ) -> impl Future<Output = Result<Option<WebhookEndpoint>, WebhookStoreError>> + Send;

    fn list(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<WebhookEndpoint>, WebhookStoreError>> + Send;

    fn change(
        &self,
        team: &TeamId,
        id: &WebhookEndpointId,
        change: &WebhookChange,
        at: Timestamp,
    ) -> impl Future<Output = Result<Option<WebhookEndpoint>, WebhookStoreError>> + Send;

    fn delete(
        &self,
        team: &TeamId,
        id: &WebhookEndpointId,
    ) -> impl Future<Output = Result<bool, WebhookStoreError>> + Send;

    fn set_secret(
        &self,
        team: &TeamId,
        id: &WebhookEndpointId,
        sealed_secret: &[u8],
        at: Timestamp,
    ) -> impl Future<Output = Result<bool, WebhookStoreError>> + Send;

    fn enqueue(
        &self,
        team: &TeamId,
        endpoint_id: &WebhookEndpointId,
        message: &WebhookMessage<'_>,
        most: usize,
    ) -> impl Future<Output = Result<WebhookQueued, WebhookStoreError>> + Send;

    fn left_out(
        &self,
        team: &TeamId,
        id: &WebhookEndpointId,
        at: Timestamp,
    ) -> impl Future<Output = Result<(), WebhookStoreError>> + Send;

    fn claim(
        &self,
        now: Timestamp,
        lease: Duration,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<WebhookDelivery>, WebhookStoreError>> + Send;

    fn end(
        &self,
        delivery: &WebhookDelivery,
        end: WebhookDeliveryEnd,
    ) -> impl Future<Output = Result<bool, WebhookStoreError>> + Send;

    fn deliveries(
        &self,
        team: &TeamId,
        endpoint_id: &WebhookEndpointId,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<WebhookDelivery>, WebhookStoreError>> + Send;

    /// Enabled endpoints on `team` that subscribe to `event`.
    fn listening(
        &self,
        team: &TeamId,
        event: WebhookEventType,
    ) -> impl Future<Output = Result<Vec<WebhookEndpoint>, WebhookStoreError>> + Send;

    /// The endpoints that listen for `event` and have yet to be queued one of `told`, each a team and a message's id.
    fn missing(
        &self,
        event: WebhookEventType,
        told: &[(&TeamId, &str)],
    ) -> impl Future<Output = Result<Vec<(usize, WebhookEndpoint)>, WebhookStoreError>> + Send;
}

/// POSTs a signed webhook body to an HTTPS URL, connecting only to public addresses.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WebhookPostError {
    /// Its host is private or local, resolves only to such addresses, or resolves to none: said in one way, so that a
    /// delivery's error never says which names the control plane's own network has.
    #[error("the webhook URL has no public address: it was not found, or is private or local")]
    Private,
    #[error("the webhook endpoint did not answer in time")]
    TimedOut,
    #[error("the webhook endpoint answered HTTP {0}")]
    Http(u16),
    #[error("the webhook could not be delivered: {0}")]
    Failed(String),
}

pub trait WebhookPoster: Send + Sync {
    /// POST `body` to `url` with the Standard Webhooks headers. Succeeds only on 2xx.
    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> impl Future<Output = Result<u16, WebhookPostError>> + Send;
}

/// Signs Standard Webhooks deliveries. The secret is `whsec_` plus standard base64; nothing here stores it.
pub trait WebhookSigner: Send + Sync {
    fn generate_secret(&self) -> String;

    /// Returns base64 of HMAC-SHA256 (without `v1,` prefix).
    fn sign(&self, secret: &str, msg_id: &str, timestamp_secs: i64, payload: &str) -> Result<String, String>;
}
