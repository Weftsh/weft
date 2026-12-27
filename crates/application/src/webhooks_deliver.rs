//! The webhooks' outbox as a control plane works it (decisions 0209 and 0236): an event queued once for each endpoint
//! that listens for it, and a pass that takes what is due, the teams in turn, and POSTs it all at once, so that no
//! endpoint waits for another's answer and no failure of one is another's.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use weft_domain::{
    MOST_WEBHOOK_DELIVERIES_WAITING, TeamId, Timestamp, WEBHOOK_GIVE_UP_AFTER, WEBHOOK_ID_HEADER,
    WEBHOOK_LEASE, WEBHOOK_SIGNATURE_HEADER, WEBHOOK_TIMESTAMP_HEADER, WebhookDelivery, WebhookDeliveryEnd,
    WebhookEndpoint, WebhookEventType, event_payload, msg_id_fits, v1_signature_header, webhook_retry_after,
};
use weft_ports::{
    Clock, Ids, Sealer, WebhookMessage, WebhookPostError, WebhookPoster, WebhookQueued, WebhookSigner,
    WebhookStore, WebhookStoreError,
};

use super::{Webhooks, WebhooksError, secret_context};

/// How many deliveries one pass claims, and POSTs at once.
pub(super) const PER_PASS: usize = 20;

/// Something that happened to `team`, for its webhooks: `about` is what it happened to, `data_json` a JSON object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Happened {
    pub team: TeamId,
    pub about: String,
    pub data_json: String,
}

/// What a pass over the outbox did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DeliveryPass {
    /// Deliveries the endpoint accepted (HTTP 2xx).
    pub sent: usize,
    /// Deliveries to try again.
    pub retrying: usize,
    /// Deliveries given up.
    pub gave_up: usize,
    /// Claims the store no longer held, or whose end it did not take, left for another pass.
    pub let_go: usize,
}

impl DeliveryPass {
    /// Whether the pass took all it could, so that more may be due already.
    pub const fn is_full(&self) -> bool {
        self.sent + self.retrying + self.gave_up + self.let_go >= PER_PASS
    }

    /// This pass and `later` together.
    #[must_use]
    pub const fn and(self, later: &Self) -> Self {
        Self {
            sent: self.sent + later.sent,
            retrying: self.retrying + later.retrying,
            gave_up: self.gave_up + later.gave_up,
            let_go: self.let_go + later.let_go,
        }
    }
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
    /// Queues `event` for every enabled endpoint on `team` that subscribes to it, and says for how many it did.
    /// `data_json` is a JSON object, and `about` what the event happened to: told again of the same, an endpoint that
    /// has the event already is queued nothing. An endpoint that cannot be queued it holds up no other.
    ///
    /// The control plane calls this when it hands a deploy to a server (`deploy.started`), when a deploy ends
    /// (`deploy.succeeded`, `deploy.failed`), and when a server is told offline (`server.offline`).
    pub async fn emit(
        &self,
        team: &TeamId,
        event: WebhookEventType,
        about: &str,
        data_json: &str,
    ) -> Result<usize, WebhooksError> {
        let msg_id = event.message_id(about);
        if !msg_id_fits(&msg_id) {
            return Err(WebhooksError::Id(format!("`{msg_id}` cannot be a webhook id")));
        }
        let at = self.clock.now();
        let (mut queued, mut failed) = (0, None);
        for endpoint in self.store.listening(team, event).await? {
            match self.queue(&endpoint, event, &msg_id, data_json, at).await {
                Ok(new) => queued += usize::from(new),
                Err(error) => failed = failed.or(Some(error)),
            }
        }
        failed.map_or(Ok(queued), |error| Err(error.into()))
    }

    /// `emit` for all that `happened`, to whichever teams, with one read of which endpoints miss what: told again of what
    /// every endpoint has, it asks no more of the store, however much that is. Nothing that cannot be queued holds up the
    /// rest: the first failure is answered once all were tried.
    pub async fn emit_missing(
        &self,
        event: WebhookEventType,
        happened: &[Happened],
    ) -> Result<usize, WebhooksError> {
        let ids: Vec<_> = happened.iter().map(|one| event.message_id(&one.about)).collect();
        let (fit, unfit): (Vec<_>, Vec<_>) = happened.iter().zip(&ids).partition(|(_, id)| msg_id_fits(id));
        let mut failed =
            unfit.first().map(|(_, id)| WebhooksError::Id(format!("`{id}` cannot be a webhook id")));
        let told: Vec<_> = fit.iter().map(|(one, id)| (&one.team, id.as_str())).collect();
        let at = self.clock.now();
        let mut queued = 0;
        for (place, endpoint) in self.store.missing(event, &told).await? {
            let Some((one, msg_id)) = fit.get(place) else { continue };
            match self.queue(&endpoint, event, msg_id, &one.data_json, at).await {
                Ok(new) => queued += usize::from(new),
                Err(error) => failed = failed.or(Some(error.into())),
            }
        }
        failed.map_or(Ok(queued), Err)
    }

    /// Queues `endpoint` the event `msg_id`, and says whether it did: not where it has it already or was removed, nor,
    /// which is logged, where too many wait for it. `at` is the event's time, read once by the caller: every endpoint
    /// told of it in one call gets the same body.
    async fn queue(
        &self,
        endpoint: &WebhookEndpoint,
        event: WebhookEventType,
        msg_id: &str,
        data_json: &str,
        at: Timestamp,
    ) -> Result<bool, WebhookStoreError> {
        let payload = event_payload(event, at, data_json);
        let message = WebhookMessage { event, msg_id, payload: &payload, due: at };
        let most = MOST_WEBHOOK_DELIVERIES_WAITING;
        match self.store.enqueue(&endpoint.team, &endpoint.id, &message, most).await? {
            WebhookQueued::Queued(_) => return Ok(true),
            WebhookQueued::Already | WebhookQueued::Gone => {}
            WebhookQueued::Full => {
                tracing::warn!(webhook = %endpoint.id, %event, "not queued: too many wait for it already");
            }
        }
        Ok(false)
    }

    /// Takes up to `PER_PASS` deliveries that are due, the teams in turn, and POSTs them at once, each under its own
    /// lease. Each one's end is kept as it comes, whatever becomes of the others.
    pub async fn deliver(&self) -> Result<DeliveryPass, WebhooksError> {
        let claimed = self.store.claim(self.clock.now(), WEBHOOK_LEASE, PER_PASS).await?;
        let ended = join_all(claimed.iter().map(|delivery| self.deliver_one(delivery)).collect()).await;
        Ok(ended.iter().fold(DeliveryPass::default(), DeliveryPass::and))
    }

    async fn deliver_one(&self, delivery: &WebhookDelivery) -> DeliveryPass {
        let end = self.outcome(delivery).await;
        let one = match &end {
            WebhookDeliveryEnd::Sent { .. } => DeliveryPass { sent: 1, ..DeliveryPass::default() },
            WebhookDeliveryEnd::Retry { .. } => DeliveryPass { retrying: 1, ..DeliveryPass::default() },
            WebhookDeliveryEnd::GaveUp { .. } => DeliveryPass { gave_up: 1, ..DeliveryPass::default() },
        };
        let let_go = DeliveryPass { let_go: 1, ..DeliveryPass::default() };
        match self.store.end(delivery, end).await {
            Ok(true) => one,
            Ok(false) => let_go,
            Err(error) => {
                tracing::warn!(webhook = %delivery.endpoint_id, delivery = delivery.id, %error, "its end was not kept");
                let_go
            }
        }
    }

    async fn outcome(&self, delivery: &WebhookDelivery) -> WebhookDeliveryEnd {
        let now = self.clock.now();
        if now > delivery.created_at.plus(WEBHOOK_GIVE_UP_AFTER) {
            return WebhookDeliveryEnd::GaveUp { error: "giving up after a day of failed deliveries".into() };
        }
        let endpoint = match self.store.get(&delivery.team, &delivery.endpoint_id).await {
            Ok(Some(endpoint)) => endpoint,
            Ok(None) => return WebhookDeliveryEnd::GaveUp { error: "the webhook was removed".into() },
            // What the store said is its operator's to read, not the team's.
            Err(error) => {
                tracing::warn!(webhook = %delivery.endpoint_id, %error, "a webhook could not be read");
                return self.retry(delivery, None, "Weft could not read this webhook");
            }
        };
        if !endpoint.enabled {
            return WebhookDeliveryEnd::GaveUp { error: "the webhook is disabled".into() };
        }
        let context = secret_context(&delivery.team, &delivery.endpoint_id);
        let signed = {
            let Ok(secret) = self.seal.open(&endpoint.sealed_secret, &context) else {
                return self.retry(delivery, None, "the signing secret does not open");
            };
            match self.signer.sign(&secret, &delivery.msg_id, unix_secs(now), &delivery.payload) {
                Ok(signature) => signature,
                Err(error) => return self.retry(delivery, None, &error),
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
        self.after_post(delivery, posted)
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
}

fn unix_secs(at: Timestamp) -> i64 {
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
