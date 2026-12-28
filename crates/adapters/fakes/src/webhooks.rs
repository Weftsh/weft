//! Webhook subscriptions and their delivery outbox, in memory.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::sync::Mutex;
use std::time::Duration;

use weft_domain::{
    MOST_WEBHOOKS, TeamId, Timestamp, WebhookChange, WebhookDelivery, WebhookDeliveryEnd,
    WebhookDeliveryStatus, WebhookEndpoint, WebhookEndpointId, WebhookEventType,
};
use weft_ports::{
    SealedAt, SealedKind, SealedStoreError, SealedValue, SealedValues, WebhookMessage, WebhookQueued,
    WebhookStore, WebhookStoreError,
};

use crate::lock;

#[derive(Default)]
struct State {
    endpoints: BTreeMap<(TeamId, WebhookEndpointId), WebhookEndpoint>,
    /// Those a test has made unreadable.
    unreadable: BTreeSet<WebhookEndpointId>,
    /// Whether a test has the store fail as a message is queued or looked for.
    refusing: bool,
    /// Whether a test has the store fail as an event left out is told.
    refusing_left_out: bool,
    deliveries: Vec<WebhookDelivery>,
    next_id: i64,
}

/// Subscriptions and the outbox. Sealed secrets stay sealed: `Debug` shows how many, not the bytes.
#[derive(Default)]
pub struct MemoryWebhooks {
    state: Mutex<State>,
}

impl MemoryWebhooks {
    /// Leaves `id` a row this release cannot read, as one a later release wrote is: left out of every list, and refused
    /// when it is asked for alone.
    pub fn make_unreadable(&self, id: &WebhookEndpointId) {
        lock(&self.state).unreadable.insert(id.clone());
    }

    /// Has every message queued from now on refused, and what is missing not read, as by a store out of reach, or, with
    /// `false`, taken and read again.
    pub fn refuse_messages(&self, refuse: bool) {
        lock(&self.state).refusing = refuse;
    }

    /// Has the time of every event left out from now on not kept, as by a store lost just then.
    pub fn refuse_left_out(&self) {
        lock(&self.state).refusing_left_out = true;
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

fn waits(row: &WebhookDelivery) -> bool {
    match row.status {
        WebhookDeliveryStatus::Succeeded | WebhookDeliveryStatus::GaveUp => false,
        WebhookDeliveryStatus::Pending
        | WebhookDeliveryStatus::Failed
        | WebhookDeliveryStatus::Delivering => true,
    }
}

impl WebhookStore for MemoryWebhooks {
    async fn create(&self, endpoint: &WebhookEndpoint) -> Result<bool, WebhookStoreError> {
        let mut state = lock(&self.state);
        if state.endpoints.keys().filter(|(team, _)| team == &endpoint.team).count() >= MOST_WEBHOOKS {
            return Ok(false);
        }
        state.endpoints.insert((endpoint.team.clone(), endpoint.id.clone()), endpoint.clone());
        Ok(true)
    }

    async fn get(
        &self,
        team: &TeamId,
        id: &WebhookEndpointId,
    ) -> Result<Option<WebhookEndpoint>, WebhookStoreError> {
        let state = lock(&self.state);
        if state.unreadable.contains(id) {
            return Err(WebhookStoreError::Unavailable(
                "a row in `webhook_endpoints` does not read back".into(),
            ));
        }
        Ok(state.endpoints.get(&(team.clone(), id.clone())).cloned())
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<WebhookEndpoint>, WebhookStoreError> {
        let state = lock(&self.state);
        let read = |hook: &&WebhookEndpoint| &hook.team == team && !state.unreadable.contains(&hook.id);
        Ok(state.endpoints.values().filter(read).cloned().collect())
    }

    async fn change(
        &self,
        team: &TeamId,
        id: &WebhookEndpointId,
        change: &WebhookChange,
        at: Timestamp,
    ) -> Result<Option<WebhookEndpoint>, WebhookStoreError> {
        let mut state = lock(&self.state);
        let Some(kept) = state.endpoints.get_mut(&(team.clone(), id.clone())) else { return Ok(None) };
        let WebhookChange { url, events, enabled } = change.clone();
        kept.url = url.unwrap_or_else(|| kept.url.clone());
        kept.events = events.unwrap_or_else(|| kept.events.clone());
        kept.enabled = enabled.unwrap_or(kept.enabled);
        kept.updated_at = at;
        Ok(Some(kept.clone()))
    }

    async fn delete(&self, team: &TeamId, id: &WebhookEndpointId) -> Result<bool, WebhookStoreError> {
        let mut state = lock(&self.state);
        let removed = state.endpoints.remove(&(team.clone(), id.clone())).is_some();
        if removed {
            state.deliveries.retain(|row| &row.endpoint_id != id);
        }
        Ok(removed)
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
        message: &WebhookMessage<'_>,
        most: usize,
    ) -> Result<WebhookQueued, WebhookStoreError> {
        let mut state = lock(&self.state);
        if state.refusing {
            return Err(WebhookStoreError::Unavailable("connection reset".into()));
        }
        if !state.endpoints.contains_key(&(team.clone(), endpoint_id.clone())) {
            return Ok(WebhookQueued::Gone);
        }
        let theirs = || state.deliveries.iter().filter(|row| &row.endpoint_id == endpoint_id);
        if theirs().any(|row| row.msg_id == message.msg_id) {
            return Ok(WebhookQueued::Already);
        }
        if theirs().filter(|row| waits(row)).count() >= most {
            return Ok(WebhookQueued::Full);
        }
        state.next_id = state.next_id.saturating_add(1);
        let id = state.next_id;
        state.deliveries.push(WebhookDelivery {
            id,
            endpoint_id: endpoint_id.clone(),
            team: team.clone(),
            event: message.event,
            msg_id: message.msg_id.to_owned(),
            payload: message.payload.to_owned(),
            status: WebhookDeliveryStatus::Pending,
            tries: 0,
            due: message.due,
            last_status_code: None,
            last_error: None,
            created_at: message.due,
            delivered_at: None,
        });
        Ok(WebhookQueued::Queued(id))
    }

    async fn left_out(
        &self,
        team: &TeamId,
        id: &WebhookEndpointId,
        at: Timestamp,
    ) -> Result<(), WebhookStoreError> {
        let mut state = lock(&self.state);
        if state.refusing_left_out {
            return Err(WebhookStoreError::Unavailable("connection reset".into()));
        }
        if let Some(kept) = state.endpoints.get_mut(&(team.clone(), id.clone())) {
            kept.left_out_at = kept.left_out_at.max(Some(at));
        }
        Ok(())
    }

    async fn claim(
        &self,
        now: Timestamp,
        lease: Duration,
        limit: usize,
    ) -> Result<Vec<WebhookDelivery>, WebhookStoreError> {
        let mut state = lock(&self.state);
        let mut waiting: Vec<&WebhookDelivery> =
            state.deliveries.iter().filter(|row| waits(row) && row.due <= now).collect();
        waiting.sort_by_key(|row| (row.due, row.id));
        // Every team's first before any team's second.
        let mut turns: BTreeMap<&TeamId, usize> = BTreeMap::new();
        let mut due: Vec<(usize, Timestamp, i64)> = Vec::with_capacity(waiting.len());
        for row in waiting {
            let turn = turns.entry(&row.team).or_default();
            *turn += 1;
            due.push((*turn, row.due, row.id));
        }
        due.sort_unstable();
        due.truncate(limit);
        let mut claimed = Vec::with_capacity(due.len());
        for (_, _, id) in due {
            let Some(row) = state.deliveries.iter_mut().find(|row| row.id == id) else { continue };
            row.tries = row.tries.saturating_add(1);
            row.status = WebhookDeliveryStatus::Delivering;
            row.due = now.plus(lease);
            claimed.push(row.clone());
        }
        claimed.sort_by_key(|row| row.id);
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
        Ok(self.list(team).await?.into_iter().filter(|endpoint| endpoint.listens_for(event)).collect())
    }

    async fn missing(
        &self,
        event: WebhookEventType,
        told: &[(&TeamId, &str)],
    ) -> Result<Vec<(usize, WebhookEndpoint)>, WebhookStoreError> {
        let mut missing = Vec::new();
        for (place, (team, msg_id)) in told.iter().enumerate() {
            let listening = self.listening(team, event).await?;
            let state = lock(&self.state);
            if state.refusing {
                return Err(WebhookStoreError::Unavailable("connection reset".into()));
            }
            let has = |hook: &WebhookEndpoint| {
                state.deliveries.iter().any(|row| row.endpoint_id == hook.id && row.msg_id == *msg_id)
            };
            missing.extend(listening.into_iter().filter(|hook| !has(hook)).map(|hook| (place, hook)));
        }
        Ok(missing)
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

#[cfg(test)]
#[path = "webhooks_tests.rs"]
mod tests;
