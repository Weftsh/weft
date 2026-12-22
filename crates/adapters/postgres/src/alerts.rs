//! `AlertStore` on Postgres (decision 0100). An alert is written with its activity entry in one statement; a claim
//! takes due alerts with a skipped row lock and counts itself in `tries`, which every later write of the claim is
//! judged by, so a claim whose lease ran out and was taken again writes nothing (`specs/tla/AlertOutbox.tla`). Naming
//! an address counts the team's under an advisory lock, so two at once never pass the most a team names.

use std::time::Duration;

use sqlx::{Postgres, Transaction};
use weft_domain::{
    Activity, Alert, AlertAddress, AlertEnd, EmailAddress, MOST_ALERT_ADDRESSES, TeamId, Timestamp,
};
use weft_ports::{AddedAddress, AlertStore, AlertStoreError};

use crate::{PgStores, corrupt, millis, timestamp};

#[path = "alert_confirmations.rs"]
mod alert_confirmations;

/// How long each mail is kept for `mails_since`.
const MAILS_KEPT: Duration = Duration::from_secs(24 * 60 * 60);

fn unavailable(error: impl std::fmt::Display) -> AlertStoreError {
    AlertStoreError::Unavailable(error.to_string())
}

fn unreadable(table: &str, what: impl std::fmt::Display) -> AlertStoreError {
    unavailable(corrupt(table, what))
}

/// How many addresses `team` names.
async fn names(tx: &mut Transaction<'static, Postgres>, team: &TeamId) -> Result<usize, AlertStoreError> {
    let (named,): (i64,) = sqlx::query_as("SELECT count(*) FROM alert_addresses WHERE team = $1")
        .bind(team.as_str())
        .fetch_one(&mut **tx)
        .await
        .map_err(unavailable)?;
    Ok(usize::try_from(named).unwrap_or(usize::MAX))
}

impl AlertStore for PgStores {
    async fn add_address(
        &self,
        team: &TeamId,
        address: &EmailAddress,
        digest: &str,
        at: Timestamp,
        until: Timestamp,
    ) -> Result<AddedAddress, AlertStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('alert_addresses:' || $1, 0))")
            .bind(team.as_str())
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let named: Option<(Option<i64>,)> =
            sqlx::query_as("SELECT confirmed_at FROM alert_addresses WHERE team = $1 AND address = $2")
                .bind(team.as_str())
                .bind(address.as_str())
                .fetch_optional(&mut *tx)
                .await
                .map_err(unavailable)?;
        let refused = match named {
            Some((Some(_),)) => Some(AddedAddress::AlreadyConfirmed),
            None if names(&mut tx, team).await? >= MOST_ALERT_ADDRESSES => Some(AddedAddress::TooMany),
            _ => alert_confirmations::count(&mut tx, team, address, at).await?.map(AddedAddress::TooSoon),
        };
        if let Some(refused) = refused {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(refused);
        }
        sqlx::query(
            "INSERT INTO alert_addresses (team, address, added_at, token_digest, token_until) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (team, address) DO UPDATE SET token_digest = $4, token_until = $5",
        )
        .bind(team.as_str())
        .bind(address.as_str())
        .bind(millis(at))
        .bind(digest)
        .bind(millis(until))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(AddedAddress::Waiting)
    }

    async fn forget_confirmation(
        &self,
        team: &TeamId,
        address: &EmailAddress,
        at: Timestamp,
    ) -> Result<(), AlertStoreError> {
        sqlx::query("DELETE FROM alert_confirmations WHERE team = $1 AND address = $2 AND at = $3")
            .bind(team.as_str())
            .bind(address.as_str())
            .bind(millis(at))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    async fn waiting(
        &self,
        digest: &str,
        now: Timestamp,
    ) -> Result<Option<(TeamId, EmailAddress)>, AlertStoreError> {
        let row: Option<(String, String)> = sqlx::query_as(
            "SELECT team, address FROM alert_addresses WHERE token_digest = $1 AND token_until >= $2",
        )
        .bind(digest)
        .bind(millis(now))
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.map(named).transpose()
    }

    async fn confirm(
        &self,
        digest: &str,
        now: Timestamp,
    ) -> Result<Option<(TeamId, EmailAddress)>, AlertStoreError> {
        let row: Option<(String, String)> = sqlx::query_as(
            "UPDATE alert_addresses SET confirmed_at = $2, token_digest = NULL, token_until = NULL \
             WHERE token_digest = $1 AND token_until >= $2 RETURNING team, address",
        )
        .bind(digest)
        .bind(millis(now))
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.map(named).transpose()
    }

    async fn remove_address(&self, team: &TeamId, address: &EmailAddress) -> Result<bool, AlertStoreError> {
        let done = sqlx::query("DELETE FROM alert_addresses WHERE team = $1 AND address = $2")
            .bind(team.as_str())
            .bind(address.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(done.rows_affected() > 0)
    }

    async fn addresses(&self, team: &TeamId) -> Result<Vec<AlertAddress>, AlertStoreError> {
        let rows: Vec<(String, i64, Option<i64>)> = sqlx::query_as(
            "SELECT address, added_at, confirmed_at FROM alert_addresses WHERE team = $1 ORDER BY added_at, seq",
        )
        .bind(team.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter()
            .map(|(address, added_at, confirmed_at)| {
                Ok(AlertAddress {
                    address: EmailAddress::parse(&address).map_err(|e| unreadable("alert_addresses", e))?,
                    added_at: timestamp(added_at),
                    confirmed_at: confirmed_at.map(timestamp),
                })
            })
            .collect()
    }

    async fn record_alert(&self, entry: Activity) -> Result<(), AlertStoreError> {
        // One statement, so the entry and its alert are written both or neither.
        sqlx::query(
            "WITH logged AS (INSERT INTO activity (team, at, by_whom, what, why, done) \
             VALUES ($1, $2, $3, $4, $5, $6)) \
             INSERT INTO alerts (team, at, by_whom, what, why, done, due) \
             SELECT $1, $2, $3, $4, $5, $6, $2 \
             WHERE EXISTS (SELECT 1 FROM alert_addresses WHERE team = $1 AND confirmed_at IS NOT NULL)",
        )
        .bind(entry.team.as_str())
        .bind(millis(entry.at))
        .bind(&entry.by)
        .bind(&entry.what)
        .bind(&entry.why)
        .bind(entry.done)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn enqueue_alert(&self, entry: Activity, due: Timestamp) -> Result<(), AlertStoreError> {
        sqlx::query(
            "INSERT INTO alerts (team, at, by_whom, what, why, done, due) \
             SELECT $1, $2, $3, $4, $5, $6, $7 \
             WHERE EXISTS (SELECT 1 FROM alert_addresses WHERE team = $1 AND confirmed_at IS NOT NULL)",
        )
        .bind(entry.team.as_str())
        .bind(millis(entry.at))
        .bind(&entry.by)
        .bind(&entry.what)
        .bind(&entry.why)
        .bind(entry.done)
        .bind(millis(due))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn withdraw_unsent(&self, team: &TeamId, what_prefix: &str) -> Result<usize, AlertStoreError> {
        let done = sqlx::query("DELETE FROM alerts WHERE team = $1 AND what LIKE $2 AND sent_to = '{}'")
            .bind(team.as_str())
            .bind(format!("{what_prefix}%"))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(usize::try_from(done.rows_affected()).unwrap_or(0))
    }

    async fn note_incident(
        &self,
        team: &TeamId,
        incident_key: &str,
        at: Timestamp,
    ) -> Result<(), AlertStoreError> {
        sqlx::query(
            "INSERT INTO alert_incidents (team, incident_key, mailed_at) VALUES ($1, $2, $3) \
             ON CONFLICT (team, incident_key) DO UPDATE SET mailed_at = EXCLUDED.mailed_at",
        )
        .bind(team.as_str())
        .bind(incident_key)
        .bind(millis(at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn last_incident(
        &self,
        team: &TeamId,
        incident_key: &str,
    ) -> Result<Option<Timestamp>, AlertStoreError> {
        let row: Option<(i64,)> =
            sqlx::query_as("SELECT mailed_at FROM alert_incidents WHERE team = $1 AND incident_key = $2")
                .bind(team.as_str())
                .bind(incident_key)
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(row.map(|(at,)| timestamp(at)))
    }

    async fn team_alert_settings(
        &self,
        team: &TeamId,
    ) -> Result<weft_domain::TeamAlertSettings, AlertStoreError> {
        let row: Option<(i32, bool)> = sqlx::query_as(
            "SELECT downtime_alert_delay_seconds, pause_alerts_during_deploy FROM team_alert_settings \
             WHERE team = $1",
        )
        .bind(team.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(match row {
            Some((seconds, pause)) => {
                weft_domain::TeamAlertSettings::from_stored(u64::try_from(seconds).unwrap_or(0), pause)
            }
            None => weft_domain::TeamAlertSettings::default(),
        })
    }

    async fn set_team_alert_settings(
        &self,
        team: &TeamId,
        settings: &weft_domain::TeamAlertSettings,
    ) -> Result<(), AlertStoreError> {
        let seconds = i32::try_from(settings.downtime_alert_delay_seconds()).unwrap_or(i32::MAX);
        sqlx::query(
            "INSERT INTO team_alert_settings (team, downtime_alert_delay_seconds, pause_alerts_during_deploy) \
             VALUES ($1, $2, $3) ON CONFLICT (team) DO UPDATE SET \
             downtime_alert_delay_seconds = EXCLUDED.downtime_alert_delay_seconds, \
             pause_alerts_during_deploy = EXCLUDED.pause_alerts_during_deploy",
        )
        .bind(team.as_str())
        .bind(seconds)
        .bind(settings.pause_alerts_during_deploy)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn claim_alerts(
        &self,
        now: Timestamp,
        lease: Duration,
        limit: usize,
    ) -> Result<Vec<Alert>, AlertStoreError> {
        let rows: Vec<AlertRow> = sqlx::query_as(
            "UPDATE alerts SET tries = tries + 1, due = $2 WHERE id IN (SELECT id FROM alerts WHERE due <= $1 \
             ORDER BY at, id LIMIT $3 FOR UPDATE SKIP LOCKED) \
             RETURNING id, team, at, by_whom, what, why, done, tries, sent_to",
        )
        .bind(millis(now))
        .bind(millis(now.plus(lease)))
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        let mut rows = rows;
        rows.sort_by_key(|row| (row.2, row.0));
        rows.into_iter().map(alert).collect()
    }

    async fn mailed(
        &self,
        alert: &Alert,
        address: &EmailAddress,
        at: Timestamp,
    ) -> Result<bool, AlertStoreError> {
        let Ok(id) = alert.id.parse::<i64>() else { return Ok(false) };
        let marked = sqlx::query(
            "WITH marked AS (UPDATE alerts SET sent_to = CASE WHEN $3 = ANY(sent_to) THEN sent_to \
             ELSE array_append(sent_to, $3) END WHERE id = $1 AND tries = $2 RETURNING team) \
             INSERT INTO alert_mails (team, at) SELECT team, $4 FROM marked",
        )
        .bind(id)
        .bind(i32::try_from(alert.tries).unwrap_or(i32::MAX))
        .bind(address.as_str())
        .bind(millis(at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        sqlx::query("DELETE FROM alert_mails WHERE team = $1 AND at < $2")
            .bind(alert.entry.team.as_str())
            .bind(millis(at.minus(MAILS_KEPT)))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(marked.rows_affected() > 0)
    }

    async fn mails_since(&self, team: &TeamId, since: Timestamp) -> Result<usize, AlertStoreError> {
        let (count,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM alert_mails WHERE team = $1 AND at >= $2")
                .bind(team.as_str())
                .bind(millis(since))
                .fetch_one(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    async fn end_alert(&self, alert: &Alert, end: AlertEnd) -> Result<bool, AlertStoreError> {
        let Ok(id) = alert.id.parse::<i64>() else { return Ok(false) };
        let tries = i32::try_from(alert.tries).unwrap_or(i32::MAX);
        let done = match end {
            AlertEnd::Retry(next) => {
                sqlx::query("UPDATE alerts SET due = $3 WHERE id = $1 AND tries = $2")
                    .bind(id)
                    .bind(tries)
                    .bind(millis(next))
                    .execute(&self.pool)
                    .await
            }
            AlertEnd::Sent | AlertEnd::Held | AlertEnd::GaveUp => {
                sqlx::query("DELETE FROM alerts WHERE id = $1 AND tries = $2")
                    .bind(id)
                    .bind(tries)
                    .execute(&self.pool)
                    .await
            }
        }
        .map_err(unavailable)?;
        Ok(done.rows_affected() > 0)
    }
}

type AlertRow = (i64, String, i64, String, String, String, bool, i32, Vec<String>);

fn alert((id, team, at, by, what, why, done, tries, sent_to): AlertRow) -> Result<Alert, AlertStoreError> {
    let team = TeamId::parse(&team).map_err(|e| unreadable("alerts", e))?;
    let sent_to = sent_to
        .iter()
        .map(|address| EmailAddress::parse(address).map_err(|e| unreadable("alerts", e)))
        .collect::<Result<_, _>>()?;
    Ok(Alert {
        id: id.to_string(),
        entry: Activity { team, at: timestamp(at), by, what, why, done },
        tries: u32::try_from(tries).unwrap_or(0),
        sent_to,
    })
}

fn named((team, address): (String, String)) -> Result<(TeamId, EmailAddress), AlertStoreError> {
    let team = TeamId::parse(&team).map_err(|e| unreadable("alert_addresses", e))?;
    let address = EmailAddress::parse(&address).map_err(|e| unreadable("alert_addresses", e))?;
    Ok((team, address))
}
