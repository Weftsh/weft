//! Each server's last Server Hygiene & Patch Status report (decision 0212).

use weft_domain::{HygieneBody, ServerHygiene, TeamId, Timestamp};
use weft_ports::{HygieneStore, HygieneStoreError};

use crate::{PgStores, corrupt, readable};

fn unavailable(error: impl std::fmt::Display) -> HygieneStoreError {
    HygieneStoreError::Unavailable(error.to_string())
}

fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

/// Since when a kept report says its server has needed attention. One another release wrote, that says nothing of it or
/// does not read, says none: the next that finds something is then the first.
fn attention_since(body: &str) -> Option<Timestamp> {
    serde_json::from_str::<HygieneBody>(body).ok()?.attention_since
}

/// A server's kept report, from its server, when it was said and what it said.
pub(crate) fn report((server, at, body): (String, i64, String)) -> Result<ServerHygiene, String> {
    let body: HygieneBody = serde_json::from_str(&body).map_err(|e| corrupt("server_hygiene", e))?;
    let server = weft_domain::ServerId::parse(&server).map_err(|e| corrupt("server_hygiene", e))?;
    Ok(body.into_report(server, Timestamp::from_millis(unsigned(at))))
}

impl HygieneStore for PgStores {
    async fn record(
        &self,
        team: &TeamId,
        said: ServerHygiene,
    ) -> Result<Option<Timestamp>, HygieneStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        // What was kept and what is kept now are one step: two reports at once would each find the server well before.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('server_hygiene:' || $1, 0))")
            .bind(said.server.as_str())
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let before: Option<(String,)> =
            sqlx::query_as("SELECT body FROM server_hygiene WHERE team = $1 AND server = $2")
                .bind(team.as_str())
                .bind(said.server.as_str())
                .fetch_optional(&mut *tx)
                .await
                .map_err(unavailable)?;
        let since = said.attention_since(before.and_then(|(body,)| attention_since(&body)));
        let body = HygieneBody { attention_since: since, ..HygieneBody::from(&said) };
        let kept: Option<(String,)> = sqlx::query_as(
            "INSERT INTO server_hygiene (server, team, at, body) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (server) DO UPDATE SET at = EXCLUDED.at, body = EXCLUDED.body \
             WHERE server_hygiene.team = EXCLUDED.team AND server_hygiene.at <= EXCLUDED.at RETURNING server",
        )
        .bind(said.server.as_str())
        .bind(team.as_str())
        .bind(signed(said.at.as_millis()))
        .bind(serde_json::to_string(&body).map_err(unavailable)?)
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(since.filter(|_| kept.is_some()))
    }

    async fn read(&self, team: &TeamId, since: Timestamp) -> Result<Vec<ServerHygiene>, HygieneStoreError> {
        let rows: Vec<(String, i64, String)> = sqlx::query_as(
            "SELECT server, at, body FROM server_hygiene \
             WHERE team = $1 AND at >= $2 ORDER BY server COLLATE \"C\"",
        )
        .bind(team.as_str())
        .bind(signed(since.as_millis()))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, report))
    }
}
