//! Outbound Standard Webhooks: subscriptions and the delivery outbox (decision 0209).

use std::future::Future;
use std::time::Duration;

use weft_domain::{
    TeamId, Timestamp, WebhookDelivery, WebhookDeliveryEnd, WebhookEndpoint, WebhookEndpointId,
    WebhookEventType,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WebhookStoreError {
    #[error("the webhook store is unavailable: {0}")]
    Unavailable(String),
}

/// Subscriptions a team names, and the outbox of deliveries to them.
///
/// - `create` / `get` / `list` / `update` / `delete` / `set_secret` keep endpoints; a team holds
///   `MOST_WEBHOOKS` at most.
/// - `enqueue` writes one delivery due at `due` for an enabled endpoint that listens for `event`.
/// - `claim` hands out up to `limit` deliveries due at `now`, oldest first, each leased until
///   `now + lease` with `tries` counting the claim.
/// - `end` records the claim's outcome only while the store still holds that claim's try count.
/// - `deliveries` lists recent rows for an endpoint, newest first, for inspection.
pub trait WebhookStore: Send + Sync {
    fn create(
        &self,
        endpoint: &WebhookEndpoint,
    ) -> impl Future<Output = Result<(), WebhookStoreError>> + Send;

    fn get(
        &self,
        team: &TeamId,
        id: &WebhookEndpointId,
    ) -> impl Future<Output = Result<Option<WebhookEndpoint>, WebhookStoreError>> + Send;

    fn list(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<WebhookEndpoint>, WebhookStoreError>> + Send;

    fn update(
        &self,
        endpoint: &WebhookEndpoint,
    ) -> impl Future<Output = Result<bool, WebhookStoreError>> + Send;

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
        event: WebhookEventType,
        msg_id: &str,
        payload: &str,
        due: Timestamp,
    ) -> impl Future<Output = Result<i64, WebhookStoreError>> + Send;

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
