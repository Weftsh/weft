//! `WebhookStore` on Postgres (decision 0209): the endpoints a team names, counted as each is made and changed a field
//! at a time, so that two changes at once both land. Their outbox is `webhook_outbox.rs`.

use std::time::Duration;

use weft_domain::{
    MOST_WEBHOOKS, TeamId, Timestamp, WebhookChange, WebhookDelivery, WebhookDeliveryEnd, WebhookEndpoint,
    WebhookEndpointId, WebhookEventType, WebhookUrl,
};
use weft_ports::{WebhookMessage, WebhookQueued, WebhookStore, WebhookStoreError};

use crate::{PgStores, corrupt, millis, readable, timestamp, webhook_outbox};

pub(crate) fn unavailable(error: impl std::fmt::Display) -> WebhookStoreError {
    WebhookStoreError::Unavailable(error.to_string())
}

pub(crate) fn limit(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn names(events: &[WebhookEventType]) -> Vec<String> {
    events.iter().copied().map(WebhookEventType::as_str).map(str::to_owned).collect()
}

type EndpointRow = (String, String, String, Vec<String>, bool, Vec<u8>, i64, i64, Option<i64>);

/// An event a later release added is one this one never sends: the endpoint listens for the rest, and keeps it. Its
/// address is read as it was kept, whatever is asked now of one a person names.
pub(crate) fn endpoint(
    (id, team, url, events, enabled, sealed_secret, created_at, updated_at, left_out_at): EndpointRow,
) -> Result<WebhookEndpoint, String> {
    let bad = |what: String| corrupt("webhook_endpoints", what);
    Ok(WebhookEndpoint {
        id: WebhookEndpointId::parse(&id).map_err(|e| bad(e.to_string()))?,
        team: TeamId::parse(&team).map_err(|e| bad(e.to_string()))?,
        url: WebhookUrl::kept(&url).map_err(|e| bad(e.to_string()))?,
        events: events.iter().filter_map(|event| WebhookEventType::parse(event)).collect(),
        enabled,
        sealed_secret,
        created_at: timestamp(created_at),
        updated_at: timestamp(updated_at),
        left_out_at: left_out_at.map(timestamp),
    })
}

macro_rules! endpoints {
    ($rest:literal) => {
        concat!(
            "SELECT id, team, url, events, enabled, sealed_secret, created_at, updated_at, left_out_at \
             FROM webhook_endpoints ",
            $rest
        )
    };
}

/// A team's endpoints that listen for an event.
pub(crate) const LISTENING: &str = endpoints!("WHERE team = $1 AND enabled AND $2 = ANY(events) ORDER BY id");

impl WebhookStore for PgStores {
    async fn create(&self, endpoint: &WebhookEndpoint) -> Result<bool, WebhookStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('webhook_endpoints:' || $1, 0))")
            .bind(endpoint.team.as_str())
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let (held,): (i64,) = sqlx::query_as("SELECT count(*) FROM webhook_endpoints WHERE team = $1")
            .bind(endpoint.team.as_str())
            .fetch_one(&mut *tx)
            .await
            .map_err(unavailable)?;
        if held >= limit(MOST_WEBHOOKS) {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(false);
        }
        sqlx::query(
            "INSERT INTO webhook_endpoints \
             (id, team, url, events, enabled, sealed_secret, created_at, updated_at) \
             VALUES ($1, $2, $3, $4::text[], $5, $6, $7, $8)",
        )
        .bind(endpoint.id.as_str())
        .bind(endpoint.team.as_str())
        .bind(endpoint.url.to_url())
        .bind(names(&endpoint.events))
        .bind(endpoint.enabled)
        .bind(&endpoint.sealed_secret)
        .bind(millis(endpoint.created_at))
        .bind(millis(endpoint.updated_at))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(true)
    }

    async fn get(
        &self,
        team: &TeamId,
        id: &WebhookEndpointId,
    ) -> Result<Option<WebhookEndpoint>, WebhookStoreError> {
        let row: Option<EndpointRow> = sqlx::query_as(endpoints!("WHERE team = $1 AND id = $2"))
            .bind(team.as_str())
            .bind(id.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;
        row.map(endpoint).transpose().map_err(unavailable)
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<WebhookEndpoint>, WebhookStoreError> {
        let rows: Vec<EndpointRow> = sqlx::query_as(endpoints!("WHERE team = $1 ORDER BY id"))
            .bind(team.as_str())
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(readable(rows, endpoint))
    }

    async fn change(
        &self,
        team: &TeamId,
        id: &WebhookEndpointId,
        change: &WebhookChange,
        at: Timestamp,
    ) -> Result<Option<WebhookEndpoint>, WebhookStoreError> {
        // The events this release does not know stay, whichever of those it knows are asked for.
        let row: Option<EndpointRow> = sqlx::query_as(
            "UPDATE webhook_endpoints SET url = COALESCE($3, url), enabled = COALESCE($5, enabled), \
             updated_at = $6, events = CASE WHEN $4::text[] IS NULL THEN events ELSE $4::text[] || \
             ARRAY(SELECT event FROM unnest(events) event WHERE event <> ALL($7::text[])) END \
             WHERE team = $1 AND id = $2 \
             RETURNING id, team, url, events, enabled, sealed_secret, created_at, updated_at, left_out_at",
        )
        .bind(team.as_str())
        .bind(id.as_str())
        .bind(change.url.as_ref().map(WebhookUrl::to_url))
        .bind(change.events.as_deref().map(names))
        .bind(change.enabled)
        .bind(millis(at))
        .bind(names(&WebhookEventType::ALL))
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.map(endpoint).transpose().map_err(unavailable)
    }

    async fn delete(&self, team: &TeamId, id: &WebhookEndpointId) -> Result<bool, WebhookStoreError> {
        let done = sqlx::query("DELETE FROM webhook_endpoints WHERE team = $1 AND id = $2")
            .bind(team.as_str())
            .bind(id.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(done.rows_affected() == 1)
    }

    async fn set_secret(
        &self,
        team: &TeamId,
        id: &WebhookEndpointId,
        sealed_secret: &[u8],
        at: Timestamp,
    ) -> Result<bool, WebhookStoreError> {
        let done = sqlx::query(
            "UPDATE webhook_endpoints SET sealed_secret = $3, updated_at = $4 WHERE team = $1 AND id = $2",
        )
        .bind(team.as_str())
        .bind(id.as_str())
        .bind(sealed_secret)
        .bind(millis(at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(done.rows_affected() == 1)
    }

    async fn enqueue(
        &self,
        team: &TeamId,
        endpoint_id: &WebhookEndpointId,
        message: &WebhookMessage<'_>,
        most: usize,
    ) -> Result<WebhookQueued, WebhookStoreError> {
        webhook_outbox::enqueue(&self.pool, (team, endpoint_id), message, most).await
    }

    async fn left_out(
        &self,
        team: &TeamId,
        id: &WebhookEndpointId,
        at: Timestamp,
    ) -> Result<(), WebhookStoreError> {
        // `GREATEST` passes over a time that is missing.
        sqlx::query(
            "UPDATE webhook_endpoints SET left_out_at = GREATEST(left_out_at, $3) WHERE team = $1 AND id = $2",
        )
        .bind(team.as_str())
        .bind(id.as_str())
        .bind(millis(at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn claim(
        &self,
        now: Timestamp,
        lease: Duration,
        n: usize,
    ) -> Result<Vec<WebhookDelivery>, WebhookStoreError> {
        webhook_outbox::claim(&self.pool, now, lease, n).await
    }

    async fn end(&self, row: &WebhookDelivery, end: WebhookDeliveryEnd) -> Result<bool, WebhookStoreError> {
        webhook_outbox::end(&self.pool, row, end).await
    }

    async fn deliveries(
        &self,
        team: &TeamId,
        endpoint_id: &WebhookEndpointId,
        n: usize,
    ) -> Result<Vec<WebhookDelivery>, WebhookStoreError> {
        webhook_outbox::deliveries(&self.pool, team, endpoint_id, n).await
    }

    async fn listening(
        &self,
        team: &TeamId,
        event: WebhookEventType,
    ) -> Result<Vec<WebhookEndpoint>, WebhookStoreError> {
        let rows: Vec<EndpointRow> = sqlx::query_as(LISTENING)
            .bind(team.as_str())
            .bind(event.as_str())
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(readable(rows, endpoint))
    }

    async fn missing(
        &self,
        event: WebhookEventType,
        told: &[(&TeamId, &str)],
    ) -> Result<Vec<(usize, WebhookEndpoint)>, WebhookStoreError> {
        webhook_outbox::missing(&self.pool, event, told).await
    }
}
