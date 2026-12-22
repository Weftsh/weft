//! `WebhookStore` on Postgres (decision 0209). A claim takes due deliveries with a skipped row lock and counts
//! itself in `tries`, which `end` is judged by, so a claim whose lease ran out and was taken again writes nothing.

use std::time::Duration;

use sqlx::PgPool;
use weft_domain::{
    TeamId, Timestamp, WebhookDelivery, WebhookDeliveryEnd, WebhookDeliveryStatus, WebhookEndpoint,
    WebhookEndpointId, WebhookEventType, WebhookUrl,
};
use weft_ports::{WebhookStore, WebhookStoreError};

use crate::{PgStores, corrupt, millis, readable, timestamp};

const ENDPOINT: &str = "webhook_endpoints";
const DELIVERY: &str = "webhook_deliveries";

fn unavailable(error: impl std::fmt::Display) -> WebhookStoreError {
    WebhookStoreError::Unavailable(error.to_string())
}

fn bad(table: &str, what: impl std::fmt::Display) -> WebhookStoreError {
    unavailable(corrupt(table, what))
}

fn limit(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn names(events: &[WebhookEventType]) -> Vec<String> {
    events.iter().copied().map(WebhookEventType::as_str).map(str::to_owned).collect()
}

type EndpointRow = (String, String, String, Vec<String>, bool, Vec<u8>, i64, i64);

/// An endpoint as kept. It goes on getting the events this release knows where it asks for one of a later release's too.
fn endpoint(
    (id, team, url, events, enabled, sealed_secret, created_at, updated_at): EndpointRow,
) -> Result<WebhookEndpoint, WebhookStoreError> {
    let events = readable(events.iter().map(|event| (&id, event)), |(_, event)| {
        WebhookEventType::parse(event).ok_or_else(|| bad(ENDPOINT, format!("event `{event}`")))
    });
    Ok(WebhookEndpoint {
        id: WebhookEndpointId::parse(&id).map_err(|e| bad(ENDPOINT, e))?,
        team: TeamId::parse(&team).map_err(|e| bad(ENDPOINT, e))?,
        url: WebhookUrl::saved(&url).map_err(|e| bad(ENDPOINT, e))?,
        events,
        enabled,
        sealed_secret,
        created_at: timestamp(created_at),
        updated_at: timestamp(updated_at),
    })
}

type DeliveryRow = (
    i64,
    String,
    String,
    String,
    String,
    String,
    String,
    i32,
    i64,
    Option<i32>,
    Option<String>,
    i64,
    Option<i64>,
);

fn delivery(row: DeliveryRow) -> Result<WebhookDelivery, WebhookStoreError> {
    let (
        id,
        endpoint_id,
        team,
        event,
        msg_id,
        payload,
        status,
        tries,
        due,
        code,
        last_error,
        created_at,
        delivered_at,
    ) = row;
    Ok(WebhookDelivery {
        id,
        endpoint_id: WebhookEndpointId::parse(&endpoint_id).map_err(|e| bad(DELIVERY, e))?,
        team: TeamId::parse(&team).map_err(|e| bad(DELIVERY, e))?,
        event: WebhookEventType::parse(&event).ok_or_else(|| bad(DELIVERY, format!("event `{event}`")))?,
        msg_id,
        payload,
        status: WebhookDeliveryStatus::parse(&status)
            .ok_or_else(|| bad(DELIVERY, format!("status `{status}`")))?,
        tries: u32::try_from(tries).map_err(|e| bad(DELIVERY, e))?,
        due: timestamp(due),
        last_status_code: code.map(|code| u16::try_from(code).map_err(|e| bad(DELIVERY, e))).transpose()?,
        last_error,
        created_at: timestamp(created_at),
        delivered_at: delivered_at.map(timestamp),
    })
}

macro_rules! endpoints {
    ($rest:literal) => {
        concat!(
            "SELECT id, team, url, events, enabled, sealed_secret, created_at, updated_at FROM webhook_endpoints ",
            $rest
        )
    };
}

macro_rules! deliveries {
    ($rest:literal) => {
        concat!(
            "SELECT id, endpoint_id, team, event, msg_id, payload, status, tries, due, last_status_code, \
             last_error, created_at, delivered_at FROM webhook_deliveries ",
            $rest
        )
    };
}

impl WebhookStore for PgStores {
    async fn create(&self, endpoint: &WebhookEndpoint) -> Result<(), WebhookStoreError> {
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
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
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
        row.map(endpoint).transpose()
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<WebhookEndpoint>, WebhookStoreError> {
        let rows: Vec<EndpointRow> = sqlx::query_as(endpoints!("WHERE team = $1 ORDER BY id"))
            .bind(team.as_str())
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(readable(rows, endpoint))
    }

    async fn update(&self, endpoint: &WebhookEndpoint) -> Result<bool, WebhookStoreError> {
        // Secret and created_at stay; only set_secret / reseal_secret write them. So do events this release does not know.
        let done = sqlx::query(
            "UPDATE webhook_endpoints SET url = $3, enabled = $5, updated_at = $6, events = $4::text[] || \
             ARRAY(SELECT event FROM unnest(events) event WHERE event <> ALL($7::text[])) \
             WHERE team = $1 AND id = $2",
        )
        .bind(endpoint.team.as_str())
        .bind(endpoint.id.as_str())
        .bind(endpoint.url.to_url())
        .bind(names(&endpoint.events))
        .bind(endpoint.enabled)
        .bind(millis(endpoint.updated_at))
        .bind(names(&WebhookEventType::ALL))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(done.rows_affected() == 1)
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
        event: WebhookEventType,
        msg_id: &str,
        payload: &str,
        due: Timestamp,
    ) -> Result<i64, WebhookStoreError> {
        let (id,): (i64,) = sqlx::query_as(
            "INSERT INTO webhook_deliveries \
             (endpoint_id, team, event, msg_id, payload, status, tries, due, created_at, lease_until) \
             VALUES ($1, $2, $3, $4, $5, 'pending', 0, $6, $6, 0) RETURNING id",
        )
        .bind(endpoint_id.as_str())
        .bind(team.as_str())
        .bind(event.as_str())
        .bind(msg_id)
        .bind(payload)
        .bind(millis(due))
        .fetch_one(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(id)
    }

    async fn claim(
        &self,
        now: Timestamp,
        lease: Duration,
        n: usize,
    ) -> Result<Vec<WebhookDelivery>, WebhookStoreError> {
        let rows: Vec<DeliveryRow> = sqlx::query_as(
            "UPDATE webhook_deliveries SET tries = tries + 1, status = 'delivering', due = $2, lease_until = $2 \
             WHERE id IN (SELECT id FROM webhook_deliveries WHERE due <= $1 AND status IN \
             ('pending', 'failed', 'delivering') ORDER BY due, id LIMIT $3 FOR UPDATE SKIP LOCKED) RETURNING id, \
             endpoint_id, team, event, msg_id, payload, status, tries, due, last_status_code, last_error, \
             created_at, delivered_at",
        )
        .bind(millis(now))
        .bind(millis(now.plus(lease)))
        .bind(limit(n))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        let mut rows = readable(rows, delivery);
        rows.sort_by_key(|row| row.id);
        Ok(rows)
    }

    async fn end(&self, row: &WebhookDelivery, end: WebhookDeliveryEnd) -> Result<bool, WebhookStoreError> {
        let tries = i32::try_from(row.tries).unwrap_or(i32::MAX);
        let done = match end {
            WebhookDeliveryEnd::Sent { at, status_code } => sqlx::query(
                "UPDATE webhook_deliveries SET status = 'succeeded', delivered_at = $4, last_status_code = $5, \
                 last_error = NULL, lease_until = 0 WHERE id = $1 AND team = $2 AND tries = $3",
            )
            .bind(row.id)
            .bind(row.team.as_str())
            .bind(tries)
            .bind(millis(at))
            .bind(i32::from(status_code))
            .execute(&self.pool)
            .await,
            WebhookDeliveryEnd::Retry { due, status_code, error } => sqlx::query(
                "UPDATE webhook_deliveries SET status = 'failed', due = $4, last_status_code = $5, last_error = $6, \
                 lease_until = 0 WHERE id = $1 AND team = $2 AND tries = $3",
            )
            .bind(row.id)
            .bind(row.team.as_str())
            .bind(tries)
            .bind(millis(due))
            .bind(status_code.map(i32::from))
            .bind(error)
            .execute(&self.pool)
            .await,
            WebhookDeliveryEnd::GaveUp { error } => sqlx::query(
                "UPDATE webhook_deliveries SET status = 'gave_up', last_error = $4, lease_until = 0 \
                 WHERE id = $1 AND team = $2 AND tries = $3",
            )
            .bind(row.id)
            .bind(row.team.as_str())
            .bind(tries)
            .bind(error)
            .execute(&self.pool)
            .await,
        }
        .map_err(unavailable)?;
        if done.rows_affected() == 1 {
            prune_oldest(&self.pool, &row.team, &row.endpoint_id).await?;
            return Ok(true);
        }
        Ok(false)
    }

    async fn deliveries(
        &self,
        team: &TeamId,
        endpoint_id: &WebhookEndpointId,
        n: usize,
    ) -> Result<Vec<WebhookDelivery>, WebhookStoreError> {
        let rows: Vec<DeliveryRow> =
            sqlx::query_as(deliveries!("WHERE team = $1 AND endpoint_id = $2 ORDER BY id DESC LIMIT $3"))
                .bind(team.as_str())
                .bind(endpoint_id.as_str())
                .bind(limit(n))
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(readable(rows, delivery))
    }

    async fn listening(
        &self,
        team: &TeamId,
        event: WebhookEventType,
    ) -> Result<Vec<WebhookEndpoint>, WebhookStoreError> {
        let rows: Vec<EndpointRow> =
            sqlx::query_as(endpoints!("WHERE team = $1 AND enabled AND $2 = ANY(events) ORDER BY id"))
                .bind(team.as_str())
                .bind(event.as_str())
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(readable(rows, endpoint))
    }
}

async fn prune_oldest(
    pool: &PgPool,
    team: &TeamId,
    endpoint_id: &WebhookEndpointId,
) -> Result<(), WebhookStoreError> {
    sqlx::query(
        "DELETE FROM webhook_deliveries WHERE team = $1 AND endpoint_id = $2 AND id IN (\
         SELECT id FROM webhook_deliveries WHERE team = $1 AND endpoint_id = $2 \
         AND status IN ('succeeded', 'gave_up') ORDER BY id DESC OFFSET $3)",
    )
    .bind(team.as_str())
    .bind(endpoint_id.as_str())
    .bind(limit(weft_domain::WEBHOOK_DELIVERIES_KEPT))
    .execute(pool)
    .await
    .map_err(unavailable)?;
    Ok(())
}
