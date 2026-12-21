//! `WebhookStore` on Postgres (decision 0209). A claim takes due deliveries with a skipped row lock and counts
//! itself in `tries`, which `end` is judged by, so a claim whose lease ran out and was taken again writes nothing.

use std::time::Duration;

use sqlx::PgPool;
use weft_domain::{
    TeamId, Timestamp, WebhookDelivery, WebhookDeliveryEnd, WebhookDeliveryStatus, WebhookEndpoint,
    WebhookEndpointId, WebhookEventType, WebhookUrl,
};
use weft_ports::{SealedAt, SealedStoreError, SealedValue, WebhookStore, WebhookStoreError};

use crate::{PgStores, corrupt, millis, timestamp};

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

fn endpoint(
    (id, team, url, events, enabled, sealed_secret, created_at, updated_at): EndpointRow,
) -> Result<WebhookEndpoint, WebhookStoreError> {
    let events = events
        .iter()
        .map(|event| WebhookEventType::parse(event).ok_or_else(|| bad(ENDPOINT, format!("event `{event}`"))))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(WebhookEndpoint {
        id: WebhookEndpointId::parse(&id).map_err(|e| bad(ENDPOINT, e))?,
        team: TeamId::parse(&team).map_err(|e| bad(ENDPOINT, e))?,
        url: WebhookUrl::parse(&url).map_err(|e| bad(ENDPOINT, e))?,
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
        rows.into_iter().map(endpoint).collect()
    }

    async fn update(&self, endpoint: &WebhookEndpoint) -> Result<bool, WebhookStoreError> {
        let done = sqlx::query(
            "UPDATE webhook_endpoints SET url = $3, events = $4::text[], enabled = $5, sealed_secret = $6, \
             created_at = $7, updated_at = $8 WHERE team = $1 AND id = $2",
        )
        .bind(endpoint.team.as_str())
        .bind(endpoint.id.as_str())
        .bind(endpoint.url.to_url())
        .bind(names(&endpoint.events))
        .bind(endpoint.enabled)
        .bind(&endpoint.sealed_secret)
        .bind(millis(endpoint.created_at))
        .bind(millis(endpoint.updated_at))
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
        let mut rows = rows.into_iter().map(delivery).collect::<Result<Vec<_>, _>>()?;
        rows.sort_by_key(|row| row.id);
        Ok(rows)
    }

    async fn end(&self, row: &WebhookDelivery, end: WebhookDeliveryEnd) -> Result<bool, WebhookStoreError> {
        let tries = i32::try_from(row.tries).unwrap_or(i32::MAX);
        let done = match end {
            WebhookDeliveryEnd::Sent { at, status_code } => sqlx::query(
                "UPDATE webhook_deliveries SET status = 'succeeded', delivered_at = $3, last_status_code = $4, \
                 last_error = NULL, lease_until = 0 WHERE id = $1 AND tries = $2",
            )
            .bind(row.id)
            .bind(tries)
            .bind(millis(at))
            .bind(i32::from(status_code))
            .execute(&self.pool)
            .await,
            WebhookDeliveryEnd::Retry { due, status_code, error } => sqlx::query(
                "UPDATE webhook_deliveries SET status = 'failed', due = $3, last_status_code = $4, last_error = $5, \
                 lease_until = 0 WHERE id = $1 AND tries = $2",
            )
            .bind(row.id)
            .bind(tries)
            .bind(millis(due))
            .bind(status_code.map(i32::from))
            .bind(error)
            .execute(&self.pool)
            .await,
            WebhookDeliveryEnd::GaveUp { error } => sqlx::query(
                "UPDATE webhook_deliveries SET status = 'gave_up', last_error = $3, lease_until = 0 \
                 WHERE id = $1 AND tries = $2",
            )
            .bind(row.id)
            .bind(tries)
            .bind(error)
            .execute(&self.pool)
            .await,
        }
        .map_err(unavailable)?;
        Ok(done.rows_affected() == 1)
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
        rows.into_iter().map(delivery).collect()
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
        rows.into_iter().map(endpoint).collect()
    }
}

/// Sealed signing secrets, a page at a time ordered by team then id (decision 0176).
pub(crate) async fn sealed_secrets(
    pool: &PgPool,
    after: Option<(&str, &str)>,
    n: usize,
) -> Result<Vec<SealedValue>, SealedStoreError> {
    let (team, id) = after.unzip();
    let rows: Vec<(String, String, Vec<u8>)> = sqlx::query_as(
        "SELECT team, id, sealed_secret FROM webhook_endpoints \
         WHERE $1::text IS NULL OR (team, id) > ($1, $2) ORDER BY team, id LIMIT $3",
    )
    .bind(team)
    .bind(id)
    .bind(limit(n))
    .fetch_all(pool)
    .await
    .map_err(|error| SealedStoreError::Unavailable(error.to_string()))?;
    rows.into_iter()
        .map(|(team, endpoint, sealed)| {
            let at = SealedAt::WebhookSecret {
                team: TeamId::parse(&team)
                    .map_err(|e| SealedStoreError::Unavailable(corrupt(ENDPOINT, e)))?,
                endpoint,
            };
            Ok(SealedValue { at, sealed })
        })
        .collect()
}

/// Puts `now` where `was` still is. Anything else of the row stays.
pub(crate) async fn reseal_secret(
    pool: &PgPool,
    team: &str,
    endpoint: &str,
    was: &[u8],
    now: &[u8],
) -> Result<bool, SealedStoreError> {
    let done = sqlx::query(
        "UPDATE webhook_endpoints SET sealed_secret = $4 WHERE team = $1 AND id = $2 AND sealed_secret = $3",
    )
    .bind(team)
    .bind(endpoint)
    .bind(was)
    .bind(now)
    .execute(pool)
    .await
    .map_err(|error| SealedStoreError::Unavailable(error.to_string()))?;
    Ok(done.rows_affected() == 1)
}
