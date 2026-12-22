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

impl HygieneStore for PgStores {
    async fn record(&self, team: &TeamId, said: ServerHygiene) -> Result<(), HygieneStoreError> {
        let body = serde_json::to_string(&HygieneBody::from(&said)).map_err(unavailable)?;
        let kept: Option<(String,)> = sqlx::query_as(
            "INSERT INTO server_hygiene (server, team, at, body) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (server) DO UPDATE SET at = EXCLUDED.at, body = EXCLUDED.body \
             WHERE server_hygiene.team = EXCLUDED.team AND server_hygiene.at <= EXCLUDED.at RETURNING server",
        )
        .bind(said.server.as_str())
        .bind(team.as_str())
        .bind(signed(said.at.as_millis()))
        .bind(body)
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        let _ = kept;
        Ok(())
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
        Ok(readable(rows, |(server, at, body)| {
            let body: HygieneBody = serde_json::from_str(&body).map_err(|e| corrupt("server_hygiene", e))?;
            let server = weft_domain::ServerId::parse(&server).map_err(|e| corrupt("server_hygiene", e))?;
            Ok::<_, String>(body.into_report(server, Timestamp::from_millis(unsigned(at))))
        }))
    }
}
