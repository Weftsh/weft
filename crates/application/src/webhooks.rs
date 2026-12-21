//! Outbound Standard Webhooks (decision 0209): a team names HTTPS endpoints, each sealed signing secret is
//! shown once, and a delivery is POSTed with `webhook-id`, `webhook-timestamp` and `webhook-signature`.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use weft_domain::{
    MOST_WEBHOOKS, WEBHOOK_GIVE_UP_AFTER, WEBHOOK_ID_HEADER, WEBHOOK_LEASE, WEBHOOK_SIGNATURE_HEADER,
    WEBHOOK_TIMESTAMP_HEADER, WebhookDelivery, WebhookDeliveryEnd, WebhookEndpoint, WebhookEndpointId,
    WebhookEventType, WebhookUrl, WebhookUrlError, event_payload, msg_id_fits, v1_signature_header,
    webhook_retry_after,
};
use weft_ports::{
    Clock, Ids, Sealer, WebhookPostError, WebhookPoster, WebhookSigner, WebhookStore, WebhookStoreError,
};

/// How many deliveries one `deliver` pass claims.
const PER_PASS: usize = 20;
/// How many claimed deliveries are POSTed at once (one slow endpoint must not stall others).
const POST_AT_ONCE: usize = 8;

/// What a pass over the outbox did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DeliveryPass {
    /// Deliveries the endpoint accepted (HTTP 2xx).
    pub sent: usize,
    /// Deliveries to try again.
    pub retrying: usize,
    /// Deliveries given up.
    pub gave_up: usize,
    /// Claims the store no longer held, left for another pass.
    pub let_go: usize,
}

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
        if self.store.list(team).await?.len() >= MOST_WEBHOOKS {
            return Err(WebhooksError::TooMany);
        }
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
        };
        self.store.create(&endpoint).await?;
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
        let mut endpoint = self.endpoint(team, id).await?;
        if let Some(url) = url {
            endpoint.url = WebhookUrl::parse(url)?;
        }
        if let Some(events) = events {
            endpoint.events = unique(events);
        }
        if let Some(enabled) = enabled {
            endpoint.enabled = enabled;
        }
        endpoint.updated_at = self.clock.now();
        if !self.store.update(&endpoint).await? {
            return Err(WebhooksError::Missing(id.clone()));
        }
        Ok(endpoint)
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
    ) -> Result<i64, WebhooksError> {
        let endpoint = self.endpoint(team, id).await?;
        let event = event.unwrap_or(WebhookEventType::DeploySucceeded);
        self.enqueue(team, &endpoint.id, event, r#"{"test":true}"#).await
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

    /// Queues `event` for every enabled endpoint on `team` that subscribes to it. `data_json` is a JSON object.
    ///
    /// The control plane calls this when it hands a deploy to a server (`deploy.started`), when that deploy's
    /// build is reported ready or failed, and when a server is told offline (`server.offline`).
    pub async fn emit(
        &self,
        team: &weft_domain::TeamId,
        event: WebhookEventType,
        data_json: &str,
    ) -> Result<usize, WebhooksError> {
        let listening = self.store.listening(team, event).await?;
        for endpoint in &listening {
            self.enqueue(team, &endpoint.id, event, data_json).await?;
        }
        Ok(listening.len())
    }

    /// Posts deliveries that are due, each under its own lease, up to `POST_AT_ONCE` POSTs at a time so one
    /// slow endpoint cannot stall every other tenant in the pass.
    pub async fn deliver(&self) -> Result<DeliveryPass, WebhooksError> {
        let mut pass = DeliveryPass::default();
        let claimed = self.store.claim(self.clock.now(), WEBHOOK_LEASE, PER_PASS).await?;
        for chunk in claimed.chunks(POST_AT_ONCE) {
            let ends = join_all(chunk.iter().map(|delivery| self.outcome(delivery)).collect()).await;
            for (delivery, end) in chunk.iter().zip(ends) {
                let end = end?;
                if !self.store.end(delivery, end.clone()).await? {
                    pass.let_go += 1;
                    continue;
                }
                match end {
                    WebhookDeliveryEnd::Sent { .. } => pass.sent += 1,
                    WebhookDeliveryEnd::Retry { .. } => pass.retrying += 1,
                    WebhookDeliveryEnd::GaveUp { .. } => pass.gave_up += 1,
                }
            }
        }
        Ok(pass)
    }

    async fn outcome(&self, delivery: &WebhookDelivery) -> Result<WebhookDeliveryEnd, WebhooksError> {
        let now = self.clock.now();
        if now > delivery.created_at.plus(WEBHOOK_GIVE_UP_AFTER) {
            return Ok(WebhookDeliveryEnd::GaveUp {
                error: "giving up after a day of failed deliveries".into(),
            });
        }
        let Some(endpoint) = self.store.get(&delivery.team, &delivery.endpoint_id).await? else {
            return Ok(WebhookDeliveryEnd::GaveUp { error: "the webhook was removed".into() });
        };
        if !endpoint.enabled {
            return Ok(WebhookDeliveryEnd::GaveUp { error: "the webhook is disabled".into() });
        };
        let signed = {
            let Ok(secret) = self
                .seal
                .open(&endpoint.sealed_secret, &secret_context(&delivery.team, &delivery.endpoint_id))
            else {
                return Ok(self.retry(delivery, None, "the signing secret does not open"));
            };
            match self.signer.sign(&secret, &delivery.msg_id, unix_secs(now), &delivery.payload) {
                Ok(signature) => signature,
                Err(error) => return Ok(self.retry(delivery, None, &error)),
            }
        };
        let timestamp = unix_secs(now).to_string();
        let signature = v1_signature_header(&signed);
        let headers = [
            (WEBHOOK_ID_HEADER, delivery.msg_id.as_str()),
            (WEBHOOK_TIMESTAMP_HEADER, timestamp.as_str()),
            (WEBHOOK_SIGNATURE_HEADER, signature.as_str()),
        ];
        let posted = self.poster.post(&endpoint.url.to_url(), &headers, delivery.payload.as_bytes()).await;
        Ok(self.after_post(delivery, posted))
    }

    fn after_post(
        &self,
        delivery: &WebhookDelivery,
        posted: Result<u16, WebhookPostError>,
    ) -> WebhookDeliveryEnd {
        match posted {
            Ok(code) if (200..300).contains(&code) => {
                WebhookDeliveryEnd::Sent { at: self.clock.now(), status_code: code }
            }
            Ok(code) | Err(WebhookPostError::Http(code)) => {
                self.retry(delivery, Some(code), &WebhookPostError::Http(code).to_string())
            }
            Err(error) => self.retry(delivery, None, &error.to_string()),
        }
    }

    fn retry(&self, delivery: &WebhookDelivery, status_code: Option<u16>, error: &str) -> WebhookDeliveryEnd {
        WebhookDeliveryEnd::Retry {
            due: self.clock.now().plus(webhook_retry_after(delivery.tries)),
            status_code,
            error: error.to_owned(),
        }
    }

    async fn endpoint(
        &self,
        team: &weft_domain::TeamId,
        id: &WebhookEndpointId,
    ) -> Result<WebhookEndpoint, WebhooksError> {
        self.store.get(team, id).await?.ok_or_else(|| WebhooksError::Missing(id.clone()))
    }

    async fn enqueue(
        &self,
        team: &weft_domain::TeamId,
        endpoint_id: &WebhookEndpointId,
        event: WebhookEventType,
        data_json: &str,
    ) -> Result<i64, WebhooksError> {
        let msg_id = self.ids.next("msg");
        if !msg_id_fits(&msg_id) {
            return Err(WebhooksError::Id(format!("`{msg_id}` cannot be a webhook id")));
        }
        let at = self.clock.now();
        Ok(self
            .store
            .enqueue(team, endpoint_id, event, &msg_id, &event_payload(event, at, data_json), at)
            .await?)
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

fn unix_secs(at: weft_domain::Timestamp) -> i64 {
    i64::try_from(at.as_millis() / 1000).unwrap_or(i64::MAX)
}

/// Polls every future until each is ready. Application forbids `tokio`; this keeps POSTs concurrent without it.
async fn join_all<F, T>(futures: Vec<F>) -> Vec<T>
where
    F: Future<Output = T>,
{
    let mut futures: Vec<Pin<Box<F>>> = futures.into_iter().map(Box::pin).collect();
    let mut outputs: Vec<Option<T>> = (0..futures.len()).map(|_| None).collect();
    std::future::poll_fn(|cx: &mut Context<'_>| {
        let mut pending = false;
        for (slot, fut) in outputs.iter_mut().zip(futures.iter_mut()) {
            if slot.is_some() {
                continue;
            }
            match fut.as_mut().poll(cx) {
                Poll::Ready(value) => *slot = Some(value),
                Poll::Pending => pending = true,
            }
        }
        if pending { Poll::Pending } else { Poll::Ready(()) }
    })
    .await;
    outputs.into_iter().flatten().collect()
}

#[cfg(test)]
#[path = "webhooks_tests.rs"]
mod tests;
