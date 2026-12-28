//! What a team is told, written in the transaction that makes the change it tells of (`specs/tla/ServerOffline.tla`,
//! `specs/tla/Uptime.tla`, `specs/tla/StepTold.tla`): the activity log and the alerts' outbox are tables of the same
//! database, so a write that fails, or a control plane that stops, leaves neither the change nor the word.

use sqlx::{Postgres, Transaction};
use weft_domain::{Activity, ServerId, Standing, TeamId, Timestamp};
use weft_ports::{EndOf, Mail, ServerStoreError, TellsOfServers, Word};

use crate::{PgStores, millis};

fn unavailable(error: impl std::fmt::Display) -> ServerStoreError {
    ServerStoreError::Unavailable(error.to_string())
}

/// Writes `word`, to be kept only with everything else `tx` holds.
pub(crate) async fn say(tx: &mut Transaction<'_, Postgres>, word: &Word) -> Result<(), sqlx::Error> {
    crate::activity::log(&mut **tx, &word.entry).await?;
    match &word.mail {
        Mail::None => Ok(()),
        Mail::From { alert, due } => mail(tx, alert, *due).await,
        Mail::End(end) => mail_end(tx, &word.entry, end).await,
    }
}

/// Puts `alert` in the outbox, due at `due`, when its team has a confirmed address.
async fn mail(
    tx: &mut Transaction<'_, Postgres>,
    alert: &Activity,
    due: Timestamp,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO alerts (team, at, by_whom, what, why, done, due) \
         SELECT $1, $2, $3, $4, $5, $6, $7 \
         WHERE EXISTS (SELECT 1 FROM alert_addresses WHERE team = $1 AND confirmed_at IS NOT NULL)",
    )
    .bind(alert.team.as_str())
    .bind(millis(alert.at))
    .bind(&alert.by)
    .bind(&alert.what)
    .bind(&alert.why)
    .bind(alert.done)
    .bind(millis(due))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn mail_end(
    tx: &mut Transaction<'_, Postgres>,
    entry: &Activity,
    end: &EndOf,
) -> Result<(), sqlx::Error> {
    let taken_back =
        sqlx::query("DELETE FROM alerts WHERE team = $1 AND starts_with(what, $2) AND sent_to = '{}'")
            .bind(entry.team.as_str())
            .bind(&end.begins)
            .execute(&mut **tx)
            .await?;
    let Some(alert) = end.alert.as_ref().filter(|_| taken_back.rows_affected() == 0) else { return Ok(()) };
    let mailed: Option<i64> =
        sqlx::query_scalar("SELECT mailed_at FROM alert_incidents WHERE team = $1 AND incident_key = $2")
            .bind(entry.team.as_str())
            .bind(&end.incident)
            .fetch_optional(&mut **tx)
            .await?;
    match mailed.is_some_and(|at| at >= millis(end.since)) {
        true => mail(tx, alert, end.due).await,
        false => Ok(()),
    }
}

/// Keeps what `tx` changed with `word`, or neither: `changed` is how many servers it changed, one or none.
async fn told(
    mut tx: Transaction<'static, Postgres>,
    changed: u64,
    word: &Word,
) -> Result<bool, ServerStoreError> {
    let said = match changed {
        0 => Ok(()),
        _ => say(&mut tx, word).await,
    };
    match changed > 0 && said.is_ok() {
        true => tx.commit().await.map_err(unavailable)?,
        // Asked for, not left to the drop: the server's row is locked until it is done.
        false => tx.rollback().await.map_err(unavailable)?,
    }
    said.map_err(unavailable)?;
    Ok(changed > 0)
}

/// `ServerStore::bury` on `on`: how many records it made, one or none. One insert-if-absent: an agent's first call
/// (`seen`, an upsert on the same key) and this cannot both make the record; whichever comes second finds it there.
pub(crate) async fn buried(
    on: impl sqlx::PgExecutor<'_>,
    server: &ServerId,
    team: &TeamId,
    now: Timestamp,
) -> Result<u64, ServerStoreError> {
    let done = sqlx::query(
        "INSERT INTO servers (id, team, agent_version, first_seen, last_seen, standing) \
         VALUES ($1, $3, '', $2, 0, 'retired') ON CONFLICT (id) DO NOTHING",
    )
    .bind(server.as_str())
    .bind(millis(now))
    .bind(team.as_str())
    .execute(on)
    .await
    .map_err(unavailable)?;
    Ok(done.rows_affected())
}

/// Each is judged against the server as it is then, and changes it with its word.
impl TellsOfServers<PgStores> for PgStores {
    async fn went_offline(
        &self,
        _: &PgStores,
        server: &ServerId,
        last: Timestamp,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let done = sqlx::query(
            "UPDATE servers SET offline_since = last_seen WHERE id = $1 AND team = $2 AND last_seen = $3 \
             AND offline_since IS NULL AND standing <> 'retired'",
        )
        .bind(server.as_str())
        .bind(word.entry.team.as_str())
        .bind(millis(last))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        told(tx, done.rows_affected(), word).await
    }

    async fn failed(
        &self,
        _: &PgStores,
        server: &ServerId,
        last: Timestamp,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let done = sqlx::query(
            "UPDATE servers SET offline_since = $3 \
             WHERE id = $1 AND team = $2 AND offline_since IS NULL AND standing <> 'retired'",
        )
        .bind(server.as_str())
        .bind(word.entry.team.as_str())
        .bind(millis(last))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        told(tx, done.rows_affected(), word).await
    }

    async fn came_back(
        &self,
        _: &PgStores,
        server: &ServerId,
        since: Timestamp,
        cutoff: Timestamp,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let done = sqlx::query(
            "UPDATE servers SET offline_since = NULL WHERE id = $1 AND team = $2 AND offline_since = $3 \
             AND last_seen > $3 AND last_seen > $4",
        )
        .bind(server.as_str())
        .bind(word.entry.team.as_str())
        .bind(millis(since))
        .bind(millis(cutoff))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        told(tx, done.rows_affected(), word).await
    }

    /// Under the pool's lock, as `ServerStore::stand` is (`crate::stand`).
    async fn stand_telling(
        &self,
        _: &PgStores,
        server: &ServerId,
        from: Standing,
        to: Standing,
        autoscaler: bool,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        let mut tx = crate::pool::locked(self).await?;
        let stands = crate::stand::stood(&mut tx, server, from, to, autoscaler).await?;
        told(tx, u64::from(stands), word).await
    }

    async fn bury_telling(
        &self,
        _: &PgStores,
        server: &ServerId,
        team: &TeamId,
        now: Timestamp,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let made = buried(&mut *tx, server, team, now).await?;
        told(tx, made, word).await
    }
}
