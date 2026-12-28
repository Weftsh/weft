//! The webhooks' outbox on Postgres (decisions 0209 and 0236). A claim takes due deliveries with a skipped row lock,
//! the teams in turn, and counts itself in `tries`, which `end` is judged by, so a claim whose lease ran out and was
//! taken again writes nothing. What is queued for an endpoint is counted, and looked for by its message's id, as its
//! row is held, so that neither two at once nor its removal come between.

use std::time::Duration;

use weft_domain::{
    TeamId, Timestamp, WEBHOOK_DELIVERIES_KEPT, WEBHOOK_GIVE_UP_AFTER, WebhookDelivery, WebhookDeliveryEnd,
    WebhookDeliveryStatus, WebhookEndpoint, WebhookEndpointId, WebhookEventType,
};
use weft_ports::{WebhookMessage, WebhookQueued, WebhookStoreError};

use crate::connections::Connections;
use crate::webhooks::{endpoint, limit, unavailable};
use crate::{corrupt, millis, readable, timestamp};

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

/// An `EndpointRow`, and the place, from 1, of what it misses.
type MissingRow = (String, String, String, Vec<String>, bool, Vec<u8>, i64, i64, Option<i64>, i64);

fn delivery(row: DeliveryRow) -> Result<WebhookDelivery, String> {
    let (
        id,
        endpoint,
        team,
        event,
        msg_id,
        payload,
        status,
        tries,
        due,
        code,
        last_error,
        created,
        delivered,
    ) = row;
    let bad = |what: String| corrupt("webhook_deliveries", what);
    Ok(WebhookDelivery {
        id,
        endpoint_id: WebhookEndpointId::parse(&endpoint).map_err(|e| bad(e.to_string()))?,
        team: TeamId::parse(&team).map_err(|e| bad(e.to_string()))?,
        event: WebhookEventType::parse(&event).ok_or_else(|| bad(format!("event `{event}`")))?,
        msg_id,
        payload,
        status: WebhookDeliveryStatus::parse(&status).ok_or_else(|| bad(format!("status `{status}`")))?,
        tries: u32::try_from(tries).map_err(|e| bad(e.to_string()))?,
        due: timestamp(due),
        last_status_code: code.map(u16::try_from).transpose().map_err(|e| bad(e.to_string()))?,
        last_error,
        created_at: timestamp(created),
        delivered_at: delivered.map(timestamp),
    })
}

pub(crate) async fn enqueue(
    pool: &Connections,
    (team, endpoint): (&TeamId, &WebhookEndpointId),
    message: &WebhookMessage<'_>,
    most: usize,
) -> Result<WebhookQueued, WebhookStoreError> {
    let mut tx = pool.begin().await.map_err(unavailable)?;
    let there: Option<(i32,)> =
        sqlx::query_as("SELECT 1 FROM webhook_endpoints WHERE team = $1 AND id = $2 FOR NO KEY UPDATE")
            .bind(team.as_str())
            .bind(endpoint.as_str())
            .fetch_optional(&mut *tx)
            .await
            .map_err(unavailable)?;
    let (already, waiting): (bool, i64) = sqlx::query_as(
        "SELECT bool_or(msg_id = $3) IS TRUE, count(*) FILTER (WHERE status NOT IN ('succeeded', 'gave_up')) \
         FROM webhook_deliveries WHERE team = $1 AND endpoint_id = $2",
    )
    .bind(team.as_str())
    .bind(endpoint.as_str())
    .bind(message.msg_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(unavailable)?;
    let refused = if there.is_none() {
        Some(WebhookQueued::Gone)
    } else if already {
        Some(WebhookQueued::Already)
    } else if waiting >= limit(most) {
        Some(WebhookQueued::Full)
    } else {
        None
    };
    if let Some(refused) = refused {
        tx.rollback().await.map_err(unavailable)?;
        return Ok(refused);
    }
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO webhook_deliveries \
         (endpoint_id, team, event, msg_id, payload, status, tries, due, created_at, lease_until) \
         VALUES ($1, $2, $3, $4, $5, 'pending', 0, $6, $6, 0) RETURNING id",
    )
    .bind(endpoint.as_str())
    .bind(team.as_str())
    .bind(message.event.as_str())
    .bind(message.msg_id)
    .bind(message.payload)
    .bind(millis(message.due))
    .fetch_one(&mut *tx)
    .await
    .map_err(unavailable)?;
    tx.commit().await.map_err(unavailable)?;
    Ok(WebhookQueued::Queued(id))
}

/// Judged by the row there is, whatever its status: a delivery that ended was queued too. Only what `enqueue` asks again
/// under the endpoint's lock decides, so two that read at once queue it once (`specs/tla/OutageEvents.tla`).
pub(crate) async fn missing(
    pool: &Connections,
    event: WebhookEventType,
    told: &[(&TeamId, &str)],
) -> Result<Vec<(usize, WebhookEndpoint)>, WebhookStoreError> {
    let (teams, ids): (Vec<_>, Vec<_>) = told.iter().map(|(team, id)| (team.as_str(), *id)).unzip();
    let rows: Vec<MissingRow> = sqlx::query_as(
        "SELECT e.id, e.team, e.url, e.events, e.enabled, e.sealed_secret, e.created_at, e.updated_at, \
         e.left_out_at, told.place FROM unnest($1::text[], $2::text[]) WITH ORDINALITY AS told (team, msg_id, place) \
         JOIN webhook_endpoints e ON e.team = told.team AND e.enabled AND $3 = ANY(e.events) \
         WHERE NOT EXISTS (SELECT 1 FROM webhook_deliveries d WHERE d.team = e.team AND d.endpoint_id = e.id \
         AND d.msg_id = told.msg_id) ORDER BY told.place, e.id",
    )
    .bind(teams)
    .bind(ids)
    .bind(event.as_str())
    .fetch_all(pool)
    .await
    .map_err(unavailable)?;
    Ok(readable(rows, |(id, team, url, events, enabled, secret, created, updated, left_out, place)| {
        let place = usize::try_from(place - 1).map_err(|e| corrupt("webhook_endpoints", e.to_string()))?;
        Ok::<_, String>((
            place,
            endpoint((id, team, url, events, enabled, secret, created, updated, left_out))?,
        ))
    }))
}

/// The due rows of each team are numbered, oldest first, and taken by that number: every team's first before any
/// team's second. The row lock is asked for outside the numbering, which Postgres will not lock under, so what makes a
/// row due is asked again there, of the row as another control plane left it.
pub(crate) async fn claim(
    pool: &Connections,
    now: Timestamp,
    lease: Duration,
    n: usize,
) -> Result<Vec<WebhookDelivery>, WebhookStoreError> {
    let rows: Vec<DeliveryRow> = sqlx::query_as(
        "UPDATE webhook_deliveries SET tries = tries + 1, status = 'delivering', due = $2, lease_until = $2 \
         WHERE id IN (SELECT id FROM webhook_deliveries WHERE id IN (SELECT id FROM (\
         SELECT id, due, row_number() OVER (PARTITION BY team ORDER BY due, id) AS turn FROM webhook_deliveries \
         WHERE due <= $1 AND status IN ('pending', 'failed', 'delivering')) AS waiting \
         ORDER BY turn, due, id LIMIT $3) \
         AND due <= $1 AND status IN ('pending', 'failed', 'delivering') FOR UPDATE SKIP LOCKED) RETURNING id, \
         endpoint_id, team, event, msg_id, payload, status, tries, due, last_status_code, last_error, \
         created_at, delivered_at",
    )
    .bind(millis(now))
    .bind(millis(now.plus(lease)))
    .bind(limit(n))
    .fetch_all(pool)
    .await
    .map_err(unavailable)?;
    let taken: Vec<_> = rows.iter().map(|row| (row.0, row.2.clone(), row.1.clone())).collect();
    let mut claimed = readable(rows, delivery);
    claimed.sort_by_key(|row| row.id);
    for (id, team, endpoint) in taken {
        if !claimed.iter().any(|row| row.id == id) {
            give_up_unread(pool, &team, id, now).await?;
            prune_oldest(pool, &team, &endpoint).await?;
        }
    }
    Ok(claimed)
}

/// A delivery this release cannot read is another release's to send, which takes it once its lease is up: it is given
/// up only as any other is, a day after it was raised.
async fn give_up_unread(
    pool: &Connections,
    team: &str,
    id: i64,
    now: Timestamp,
) -> Result<(), WebhookStoreError> {
    sqlx::query(
        "UPDATE webhook_deliveries SET status = 'gave_up', lease_until = 0, \
         last_error = 'no control plane could read this delivery for a day' \
         WHERE team = $1 AND id = $2 AND created_at < $3",
    )
    .bind(team)
    .bind(id)
    .bind(millis(now.minus(WEBHOOK_GIVE_UP_AFTER)))
    .execute(pool)
    .await
    .map_err(unavailable)?;
    Ok(())
}

pub(crate) async fn end(
    pool: &Connections,
    row: &WebhookDelivery,
    end: WebhookDeliveryEnd,
) -> Result<bool, WebhookStoreError> {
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
        .execute(pool)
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
        .execute(pool)
        .await,
        WebhookDeliveryEnd::GaveUp { error } => sqlx::query(
            "UPDATE webhook_deliveries SET status = 'gave_up', last_error = $4, lease_until = 0 \
             WHERE id = $1 AND team = $2 AND tries = $3",
        )
        .bind(row.id)
        .bind(row.team.as_str())
        .bind(tries)
        .bind(error)
        .execute(pool)
        .await,
    }
    .map_err(unavailable)?;
    if done.rows_affected() == 1 {
        prune_oldest(pool, row.team.as_str(), row.endpoint_id.as_str()).await?;
        return Ok(true);
    }
    Ok(false)
}

pub(crate) async fn deliveries(
    pool: &Connections,
    team: &TeamId,
    endpoint: &WebhookEndpointId,
    n: usize,
) -> Result<Vec<WebhookDelivery>, WebhookStoreError> {
    let rows: Vec<DeliveryRow> = sqlx::query_as(
        "SELECT id, endpoint_id, team, event, msg_id, payload, status, tries, due, last_status_code, \
         last_error, created_at, delivered_at FROM webhook_deliveries \
         WHERE team = $1 AND endpoint_id = $2 ORDER BY id DESC LIMIT $3",
    )
    .bind(team.as_str())
    .bind(endpoint.as_str())
    .bind(limit(n))
    .fetch_all(pool)
    .await
    .map_err(unavailable)?;
    Ok(readable(rows, delivery))
}

/// Every end forgets the endpoint's oldest ended deliveries past the hundred it keeps, and what waits is bounded as it is
/// queued: so an endpoint's rows are, with nothing that sweeps them by age.
async fn prune_oldest(pool: &Connections, team: &str, endpoint: &str) -> Result<(), WebhookStoreError> {
    sqlx::query(
        "DELETE FROM webhook_deliveries WHERE team = $1 AND endpoint_id = $2 AND id IN (\
         SELECT id FROM webhook_deliveries WHERE team = $1 AND endpoint_id = $2 \
         AND status IN ('succeeded', 'gave_up') ORDER BY id DESC OFFSET $3)",
    )
    .bind(team)
    .bind(endpoint)
    .bind(limit(WEBHOOK_DELIVERIES_KEPT))
    .execute(pool)
    .await
    .map_err(unavailable)?;
    Ok(())
}
