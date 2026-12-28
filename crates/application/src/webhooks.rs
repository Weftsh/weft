//! Outbound Standard Webhooks (decision 0209): a team names HTTPS endpoints, each sealed signing secret is
//! shown once, and a delivery is POSTed with `webhook-id`, `webhook-timestamp` and `webhook-signature`.

use weft_domain::{
    MOST_WEBHOOK_DELIVERIES_WAITING, MOST_WEBHOOKS, WebhookChange, WebhookDelivery, WebhookEndpoint,
    WebhookEndpointId, WebhookEventType, WebhookUrl, WebhookUrlError, event_payload, msg_id_fits,
};
use weft_ports::{
    Clock, Ids, Sealer, WebhookMessage, WebhookPoster, WebhookQueued, WebhookSigner, WebhookStore,
    WebhookStoreError,
};

pub use deliver::{DeliveryPass, Happened};

/// A webhook just created or rotated. `secret` is the plaintext `whsec_…`, shown this once.
#[derive(Clone, PartialEq, Eq)]
pub struct ShownSecret {
    pub endpoint: WebhookEndpoint,
    pub secret: String,
}

impl std::fmt::Debug for ShownSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShownSecret")
            .field("endpoint", &self.endpoint.id)
            .field("url", &self.endpoint.url)
            .field("secret", &"<hidden>")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WebhooksError {
    #[error(transparent)]
    Url(#[from] WebhookUrlError),
    #[error("a team names {MOST_WEBHOOKS} webhooks at most: remove one first")]
    TooMany,
    #[error(
        "{MOST_WEBHOOK_DELIVERIES_WAITING} deliveries wait for this webhook: try again once some are sent"
    )]
    Full,
    #[error("no webhook `{0}`")]
    Missing(WebhookEndpointId),
    #[error("{0}")]
    Id(String),
    #[error(transparent)]
    Store(#[from] WebhookStoreError),
}

/// The ports webhook use cases need. `seal` seals signing secrets; `signer` makes and signs with them.
pub struct Webhooks<
    'a,
    Store: ?Sized,
    Poster: ?Sized,
    Signer: ?Sized,
    Seal: ?Sized,
    Ids: ?Sized,
    Clock: ?Sized,
> {
    pub store: &'a Store,
    pub poster: &'a Poster,
    pub signer: &'a Signer,
    pub seal: &'a Seal,
    pub ids: &'a Ids,
    pub clock: &'a Clock,
}

impl<Store: ?Sized, Poster: ?Sized, Signer: ?Sized, Seal: ?Sized, Ids: ?Sized, Clock: ?Sized> std::fmt::Debug
    for Webhooks<'_, Store, Poster, Signer, Seal, Ids, Clock>
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Webhooks").finish_non_exhaustive()
    }
}

/// What a signing secret is sealed to: its team and endpoint, so a secret copied onto another row does not open.
pub fn secret_context(team: &weft_domain::TeamId, endpoint_id: &WebhookEndpointId) -> String {
    format!("team/{}/webhook/{}", team.as_str(), endpoint_id.as_str())
}

impl<Store, Poster, Signer, Seal, I, C> Webhooks<'_, Store, Poster, Signer, Seal, I, C>
where
    Store: WebhookStore + ?Sized,
    Poster: WebhookPoster + ?Sized,
    Signer: WebhookSigner + ?Sized,
    Seal: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    pub async fn list(&self, team: &weft_domain::TeamId) -> Result<Vec<WebhookEndpoint>, WebhooksError> {
        Ok(self.store.list(team).await?)
    }

    /// Names an endpoint. The signing secret is in the result and nowhere else.
    pub async fn create(
        &self,
        team: &weft_domain::TeamId,
        url: &str,
        events: &[WebhookEventType],
        enabled: bool,
    ) -> Result<ShownSecret, WebhooksError> {
        let url = WebhookUrl::parse(url)?;
        let events = unique(events);
        let id = fresh_id(self.ids)?;
        let secret = self.signer.generate_secret();
        let now = self.clock.now();
        let endpoint = WebhookEndpoint {
            id: id.clone(),
            team: team.clone(),
            url,
            events,
            enabled,
            sealed_secret: self.seal.seal(&secret, &secret_context(team, &id)),
            created_at: now,
            updated_at: now,
            left_out_at: None,
        };
        if !self.store.create(&endpoint).await? {
            return Err(WebhooksError::TooMany);
        }
        Ok(ShownSecret { endpoint, secret })
    }

    pub async fn get(
        &self,
        team: &weft_domain::TeamId,
        id: &WebhookEndpointId,
    ) -> Result<Option<WebhookEndpoint>, WebhooksError> {
        Ok(self.store.get(team, id).await?)
    }

    /// Changes the URL, the events, or the enable flag. A field left `None` stays as it is.
    pub async fn update(
        &self,
        team: &weft_domain::TeamId,
        id: &WebhookEndpointId,
        url: Option<&str>,
        events: Option<&[WebhookEventType]>,
        enabled: Option<bool>,
    ) -> Result<WebhookEndpoint, WebhooksError> {
        let url = url.map(WebhookUrl::parse).transpose()?;
        let change = WebhookChange { url, events: events.map(unique), enabled };
        let changed = self.store.change(team, id, &change, self.clock.now()).await?;
        changed.ok_or_else(|| WebhooksError::Missing(id.clone()))
    }

    /// Removes the endpoint. Whether it was there.
    pub async fn delete(
        &self,
        team: &weft_domain::TeamId,
        id: &WebhookEndpointId,
    ) -> Result<bool, WebhooksError> {
        Ok(self.store.delete(team, id).await?)
    }

    /// Replaces the signing secret. The new secret is in the result and nowhere else.
    pub async fn rotate_secret(
        &self,
        team: &weft_domain::TeamId,
        id: &WebhookEndpointId,
    ) -> Result<ShownSecret, WebhooksError> {
        let mut endpoint = self.endpoint(team, id).await?;
        let secret = self.signer.generate_secret();
        let now = self.clock.now();
        let sealed = self.seal.seal(&secret, &secret_context(team, id));
        if !self.store.set_secret(team, id, &sealed, now).await? {
            return Err(WebhooksError::Missing(id.clone()));
        }
        endpoint.sealed_secret = sealed;
        endpoint.updated_at = now;
        Ok(ShownSecret { endpoint, secret })
    }

    /// Enqueues one delivery (default `deploy.succeeded`) so a receiver can be checked.
    pub async fn test(
        &self,
        team: &weft_domain::TeamId,
        id: &WebhookEndpointId,
        event: Option<WebhookEventType>,
    ) -> Result<(i64, WebhookEventType), WebhooksError> {
        let asked = self.endpoint(team, id).await?.events;
        let event = event.or(asked.first().copied()).unwrap_or(WebhookEventType::DeploySucceeded);
        let msg_id = self.ids.next("msg");
        if !msg_id_fits(&msg_id) {
            return Err(WebhooksError::Id(format!("`{msg_id}` cannot be a webhook id")));
        }
        let at = self.clock.now();
        let payload = event_payload(event, at, r#"{"test":true}"#);
        let message = WebhookMessage { event, msg_id: &msg_id, payload: &payload, due: at };
        match self.store.enqueue(team, id, &message, MOST_WEBHOOK_DELIVERIES_WAITING).await? {
            WebhookQueued::Queued(delivery) => Ok((delivery, event)),
            WebhookQueued::Full => Err(WebhooksError::Full),
            WebhookQueued::Gone => Err(WebhooksError::Missing(id.clone())),
            WebhookQueued::Already => Err(WebhooksError::Id(format!("`{msg_id}` was used before"))),
        }
    }

    /// Recent deliveries for an endpoint, newest first.
    pub async fn deliveries(
        &self,
        team: &weft_domain::TeamId,
        id: &WebhookEndpointId,
    ) -> Result<Vec<WebhookDelivery>, WebhooksError> {
        self.endpoint(team, id).await?;
        Ok(self.store.deliveries(team, id, weft_domain::WEBHOOK_DELIVERIES_KEPT).await?)
    }

    async fn endpoint(
        &self,
        team: &weft_domain::TeamId,
        id: &WebhookEndpointId,
    ) -> Result<WebhookEndpoint, WebhooksError> {
        self.store.get(team, id).await?.ok_or_else(|| WebhooksError::Missing(id.clone()))
    }
}

fn fresh_id(ids: &(impl Ids + ?Sized)) -> Result<WebhookEndpointId, WebhooksError> {
    let raw = ids.next("whook");
    WebhookEndpointId::parse(&raw).map_err(|error| WebhooksError::Id(error.to_string()))
}

fn unique(events: &[WebhookEventType]) -> Vec<WebhookEventType> {
    let mut kept = Vec::new();
    for event in events {
        if !kept.contains(event) {
            kept.push(*event);
        }
    }
    kept
}

#[path = "webhooks_deliver.rs"]
mod deliver;

#[cfg(test)]
#[path = "webhooks_tests.rs"]
mod tests;
