//! Confirmation mails counted (decision 0100): how often an address that has not agreed to it is mailed. Counted and
//! kept in the transaction that names the address, under its team's lock and then the address's, always in that order,
//! so of two teams naming one address at once each counts the other's.

use sqlx::{Postgres, Transaction};
use weft_domain::{CONFIRMATIONS_KEPT, ConfirmationWait, ConfirmationsSent, EmailAddress, TeamId, Timestamp};
use weft_ports::AlertStoreError;

use super::unavailable;
use crate::{millis, timestamp};

/// Counts one more to `address` for `team` at `now`, or says when it may be sent, in which case nothing is kept.
pub(super) async fn count(
    tx: &mut Transaction<'static, Postgres>,
    team: &TeamId,
    address: &EmailAddress,
    now: Timestamp,
) -> Result<Option<ConfirmationWait>, AlertStoreError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('alert_confirmations:' || $1, 0))")
        .bind(address.as_str())
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    let since = millis(now.minus(CONFIRMATIONS_KEPT));
    let rows: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT team, address, at FROM alert_confirmations WHERE at > $3 AND (team = $1 OR address = $2) ORDER BY at",
    )
    .bind(team.as_str())
    .bind(address.as_str())
    .bind(since)
    .fetch_all(&mut **tx)
    .await
    .map_err(unavailable)?;
    let mut sent = ConfirmationsSent::default();
    for (by, to, at) in rows {
        let (ours, theirs, at) = (by == team.as_str(), to == address.as_str(), timestamp(at));
        if ours {
            sent.by_team.push(at);
        }
        if theirs {
            sent.to_address.push(at);
        }
        if ours && theirs {
            sent.to_one.push(at);
        }
    }
    if let Some(wait) = sent.too_soon(now) {
        return Ok(Some(wait));
    }
    sqlx::query("DELETE FROM alert_confirmations WHERE at <= $1")
        .bind(since)
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    sqlx::query("INSERT INTO alert_confirmations (team, address, at) VALUES ($1, $2, $3)")
        .bind(team.as_str())
        .bind(address.as_str())
        .bind(millis(now))
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    Ok(None)
}
