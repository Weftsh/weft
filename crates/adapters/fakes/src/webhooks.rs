//! Webhook subscriptions and their delivery outbox, in memory, and a poster that answers what a test scripts.

use std::collections::BTreeMap;
use std::ops::Bound;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Poll;
use std::time::Duration;

use weft_domain::{
    TeamId, Timestamp, WebhookDelivery, WebhookDeliveryEnd, WebhookDeliveryStatus, WebhookEndpoint,
    WebhookEndpointId, WebhookEventType,
};
use weft_ports::{
    SealedAt, SealedKind, SealedStoreError, SealedValue, SealedValues, WebhookPostError, WebhookPoster,
    WebhookStore, WebhookStoreError,
};

use crate::lock;

struct State {
    endpoints: BTreeMap<(TeamId, WebhookEndpointId), WebhookEndpoint>,
    deliveries: Vec<WebhookDelivery>,
    next_id: i64,
}

/// Subscriptions and the outbox. Sealed secrets stay sealed: `Debug` shows how many, not the bytes.
pub struct MemoryWebhooks {
    state: Mutex<State>,
}

impl Default for MemoryWebhooks {
    fn default() -> Self {
        Self { state: Mutex::new(State { endpoints: BTreeMap::new(), deliveries: Vec::new(), next_id: 0 }) }
    }
}

impl std::fmt::Debug for MemoryWebhooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = lock(&self.state);
        f.debug_struct("MemoryWebhooks")
            .field("endpoints", &state.endpoints.len())
            .field("deliveries", &state.deliveries.len())
            .finish()
    }
}

/// Keeps the newest `WEBHOOK_DELIVERIES_KEPT` terminal rows for one endpoint; older succeeded/gave-up go.
fn prune_oldest(deliveries: &mut Vec<WebhookDelivery>, team: &TeamId, endpoint_id: &WebhookEndpointId) {
    let mut terminal: Vec<(i64, usize)> = deliveries
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            &row.team == team
                && &row.endpoint_id == endpoint_id
                && matches!(row.status, WebhookDeliveryStatus::Succeeded | WebhookDeliveryStatus::GaveUp)
        })
        .map(|(index, row)| (row.id, index))
        .collect();
    terminal.sort_by_key(|&(id, _)| std::cmp::Reverse(id));
    let drop: std::collections::BTreeSet<usize> =
        terminal.into_iter().skip(weft_domain::WEBHOOK_DELIVERIES_KEPT).map(|(_, index)| index).collect();
    if drop.is_empty() {
        return;
    }
    let mut index = 0;
    deliveries.retain(|_| {
        let keep = !drop.contains(&index);
        index += 1;
        keep
    });
}

fn claimable(row: &WebhookDelivery, now: Timestamp) -> bool {
    match row.status {
        WebhookDeliveryStatus::Succeeded | WebhookDeliveryStatus::GaveUp => false,
        WebhookDeliveryStatus::Pending
        | WebhookDeliveryStatus::Failed
        | WebhookDeliveryStatus::Delivering => row.due <= now,
    }
}

impl WebhookStore for MemoryWebhooks {
    async fn create(&self, endpoint: &WebhookEndpoint) -> Result<(), WebhookStoreError> {
        lock(&self.state).endpoints.insert((endpoint.team.clone(), endpoint.id.clone()), endpoint.clone());
        Ok(())
    }

    async fn get(
        &self,
        team: &TeamId,
        id: &WebhookEndpointId,
    ) -> Result<Option<WebhookEndpoint>, WebhookStoreError> {
        Ok(lock(&self.state).endpoints.get(&(team.clone(), id.clone())).cloned())
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<WebhookEndpoint>, WebhookStoreError> {
        Ok(lock(&self.state).endpoints.values().filter(|endpoint| &endpoint.team == team).cloned().collect())
    }

    async fn update(&self, endpoint: &WebhookEndpoint) -> Result<bool, WebhookStoreError> {
        let mut state = lock(&self.state);
        let Some(kept) = state.endpoints.get_mut(&(endpoint.team.clone(), endpoint.id.clone())) else {
            return Ok(false);
        };
        // Keep the sealed secret and created_at: only `set_secret` / `reseal` may change them.
        let sealed_secret = kept.sealed_secret.clone();
        let created_at = kept.created_at;
        *kept = endpoint.clone();
        kept.sealed_secret = sealed_secret;
        kept.created_at = created_at;
        Ok(true)
    }

    async fn delete(&self, team: &TeamId, id: &WebhookEndpointId) -> Result<bool, WebhookStoreError> {
        Ok(lock(&self.state).endpoints.remove(&(team.clone(), id.clone())).is_some())
    }

    async fn set_secret(
        &self,
        team: &TeamId,
        id: &WebhookEndpointId,
        sealed_secret: &[u8],
        at: Timestamp,
    ) -> Result<bool, WebhookStoreError> {
        let mut state = lock(&self.state);
        let Some(endpoint) = state.endpoints.get_mut(&(team.clone(), id.clone())) else {
            return Ok(false);
        };
        endpoint.sealed_secret = sealed_secret.to_vec();
        endpoint.updated_at = at;
        Ok(true)
    }

    async fn enqueue(
        &self,
        team: &TeamId,
        endpoint_id: &WebhookEndpointId,
        event: WebhookEventType,
        msg_id: &str,
        payload: &str,
        due: Timestamp,
    ) -> Result<i64, WebhookStoreError> {
        let mut state = lock(&self.state);
        state.next_id = state.next_id.saturating_add(1);
        let id = state.next_id;
        state.deliveries.push(WebhookDelivery {
            id,
            endpoint_id: endpoint_id.clone(),
            team: team.clone(),
            event,
            msg_id: msg_id.to_owned(),
            payload: payload.to_owned(),
            status: WebhookDeliveryStatus::Pending,
            tries: 0,
            due,
            last_status_code: None,
            last_error: None,
            created_at: due,
            delivered_at: None,
        });
        Ok(id)
    }

    async fn claim(
        &self,
        now: Timestamp,
        lease: Duration,
        limit: usize,
    ) -> Result<Vec<WebhookDelivery>, WebhookStoreError> {
        let mut state = lock(&self.state);
        let mut due: Vec<(Timestamp, i64)> =
            state.deliveries.iter().filter(|row| claimable(row, now)).map(|row| (row.due, row.id)).collect();
        due.sort();
        due.truncate(limit);
        let mut claimed = Vec::with_capacity(due.len());
        for (_, id) in due {
            let Some(row) = state.deliveries.iter_mut().find(|row| row.id == id) else { continue };
            row.tries = row.tries.saturating_add(1);
            row.status = WebhookDeliveryStatus::Delivering;
            row.due = now.plus(lease);
            claimed.push(row.clone());
        }
        Ok(claimed)
    }

    async fn end(
        &self,
        delivery: &WebhookDelivery,
        end: WebhookDeliveryEnd,
    ) -> Result<bool, WebhookStoreError> {
        let mut state = lock(&self.state);
        let Some(row) =
            state.deliveries.iter_mut().find(|row| row.id == delivery.id && row.tries == delivery.tries)
        else {
            return Ok(false);
        };
        match end {
            WebhookDeliveryEnd::Sent { at, status_code } => {
                row.status = WebhookDeliveryStatus::Succeeded;
                row.delivered_at = Some(at);
                row.last_status_code = Some(status_code);
                row.last_error = None;
            }
            WebhookDeliveryEnd::Retry { due, status_code, error } => {
                row.status = WebhookDeliveryStatus::Failed;
                row.due = due;
                row.last_status_code = status_code;
                row.last_error = Some(error);
            }
            WebhookDeliveryEnd::GaveUp { error } => {
                row.status = WebhookDeliveryStatus::GaveUp;
                row.last_error = Some(error);
            }
        }
        let team = row.team.clone();
        let endpoint_id = row.endpoint_id.clone();
        prune_oldest(&mut state.deliveries, &team, &endpoint_id);
        Ok(true)
    }

    async fn deliveries(
        &self,
        team: &TeamId,
        endpoint_id: &WebhookEndpointId,
        limit: usize,
    ) -> Result<Vec<WebhookDelivery>, WebhookStoreError> {
        let mut rows: Vec<WebhookDelivery> = lock(&self.state)
            .deliveries
            .iter()
            .filter(|row| &row.team == team && &row.endpoint_id == endpoint_id)
            .cloned()
            .collect();
        rows.sort_by_key(|row| std::cmp::Reverse(row.id));
        rows.truncate(limit);
        Ok(rows)
    }

    async fn listening(
        &self,
        team: &TeamId,
        event: WebhookEventType,
    ) -> Result<Vec<WebhookEndpoint>, WebhookStoreError> {
        Ok(lock(&self.state)
            .endpoints
            .values()
            .filter(|endpoint| &endpoint.team == team && endpoint.listens_for(event))
            .cloned()
            .collect())
    }
}

fn placed(at: &SealedAt) -> Option<(TeamId, WebhookEndpointId)> {
    let SealedAt::WebhookSecret { team, endpoint } = at else { return None };
    Some((team.clone(), WebhookEndpointId::parse(endpoint).ok()?))
}

impl SealedValues for MemoryWebhooks {
    async fn sealed(
        &self,
        kind: SealedKind,
        after: Option<&SealedAt>,
        limit: usize,
    ) -> Result<Vec<SealedValue>, SealedStoreError> {
        if kind != SealedKind::WebhookSecrets {
            return Ok(Vec::new());
        }
        let start = match after {
            None => None,
            Some(at) => match placed(at) {
                Some(key) => Some(key),
                None => return Ok(Vec::new()),
            },
        };
        let state = lock(&self.state);
        let from = start.map_or(Bound::Unbounded, Bound::Excluded);
        Ok(state
            .endpoints
            .range((from, Bound::Unbounded))
            .take(limit)
            .map(|((team, id), endpoint)| SealedValue {
                at: SealedAt::WebhookSecret { team: team.clone(), endpoint: id.as_str().to_owned() },
                sealed: endpoint.sealed_secret.clone(),
            })
            .collect())
    }

    async fn reseal(&self, value: &SealedValue, now: &[u8]) -> Result<bool, SealedStoreError> {
        let Some(key) = placed(&value.at) else { return Ok(false) };
        let mut state = lock(&self.state);
        let Some(endpoint) = state.endpoints.get_mut(&key) else { return Ok(false) };
        if endpoint.sealed_secret != value.sealed {
            return Ok(false);
        }
        endpoint.sealed_secret = now.to_vec();
        Ok(true)
    }
}

/// One POST the poster was asked to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedPost {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone)]
enum Answer {
    Status(u16),
    Error(WebhookPostError),
}

/// A poster whose answer a test sets: success, an HTTP status, or a private address.
#[derive(Debug)]
pub struct MemoryWebhookPoster {
    answer: Mutex<Answer>,
    posts: Mutex<Vec<RecordedPost>>,
    /// When set, each POST waits until this many are in flight together (proves concurrent delivery).
    wait_for: Mutex<Option<usize>>,
    inflight: AtomicUsize,
    peak: AtomicUsize,
}

impl MemoryWebhookPoster {
    pub fn succeeding() -> Self {
        Self {
            answer: Mutex::new(Answer::Status(200)),
            posts: Mutex::new(Vec::new()),
            wait_for: Mutex::new(None),
            inflight: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
        }
    }

    pub fn succeed(&self, status: u16) {
        *lock(&self.answer) = Answer::Status(status);
    }

    pub fn fail_http(&self, status: u16) {
        *lock(&self.answer) = Answer::Error(WebhookPostError::Http(status));
    }

    pub fn fail_private(&self) {
        *lock(&self.answer) = Answer::Error(WebhookPostError::Private);
    }

    /// Each POST stays pending until `n` are in flight at once, then all proceed.
    pub fn wait_until_inflight(&self, n: usize) {
        *lock(&self.wait_for) = Some(n);
    }

    pub fn peak_inflight(&self) -> usize {
        self.peak.load(Ordering::SeqCst)
    }

    pub fn posts(&self) -> Vec<RecordedPost> {
        lock(&self.posts).clone()
    }
}

impl WebhookPoster for MemoryWebhookPoster {
    async fn post(&self, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<u16, WebhookPostError> {
        lock(&self.posts).push(RecordedPost {
            url: url.to_owned(),
            headers: headers.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect(),
            body: body.to_owned(),
        });
        let now = self.inflight.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(now, Ordering::SeqCst);
        let wait_for = *lock(&self.wait_for);
        if let Some(need) = wait_for {
            std::future::poll_fn(|_| {
                if self.peak.load(Ordering::SeqCst) >= need { Poll::Ready(()) } else { Poll::Pending }
            })
            .await;
        }
        self.inflight.fetch_sub(1, Ordering::SeqCst);
        let answer = lock(&self.answer).clone();
        match answer {
            Answer::Status(code) if (200..300).contains(&code) => Ok(code),
            Answer::Status(code) => Err(WebhookPostError::Http(code)),
            Answer::Error(error) => Err(error),
        }
    }
}

#[cfg(test)]
#[path = "webhooks_tests.rs"]
mod tests;
