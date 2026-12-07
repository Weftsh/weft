//! The values of DNS-01 challenges servers asked for (decision 0101): a row each, kept by (server, name, value) under
//! a lease that a store of the same moves.

use weft_domain::{ServerId, Timestamp};
use weft_ports::{ChallengeStore, ServerStoreError, StoredChallenge};

use crate::PgStores;

fn unavailable(error: impl std::fmt::Display) -> ServerStoreError {
    ServerStoreError::Unavailable(error.to_string())
}

fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

impl ChallengeStore for PgStores {
    /// What ran out is forgotten in the same transaction, so the table holds no more than the live leases and those
    /// that ran out since the last store.
    async fn store_challenge(
        &self,
        challenge: StoredChallenge,
        now: Timestamp,
    ) -> Result<(), ServerStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query("DELETE FROM challenges WHERE until <= $1")
            .bind(signed(now.as_millis()))
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        sqlx::query(
            "INSERT INTO challenges (server, name, value, until) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (server, name, value) DO UPDATE SET until = EXCLUDED.until",
        )
        .bind(challenge.server.as_str())
        .bind(&challenge.name)
        .bind(&challenge.value)
        .bind(signed(challenge.until.as_millis()))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)
    }

    async fn drop_challenge(
        &self,
        server: &ServerId,
        name: &str,
        value: &str,
    ) -> Result<(), ServerStoreError> {
        sqlx::query("DELETE FROM challenges WHERE server = $1 AND name = $2 AND value = $3")
            .bind(server.as_str())
            .bind(name)
            .bind(value)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    async fn live_challenges(&self, now: Timestamp) -> Result<Vec<StoredChallenge>, ServerStoreError> {
        let rows: Vec<(String, String, String, i64)> = sqlx::query_as(
            "SELECT server, name, value, until FROM challenges WHERE until > $1 \
             ORDER BY name COLLATE \"C\", value COLLATE \"C\", server COLLATE \"C\"",
        )
        .bind(signed(now.as_millis()))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter()
            .map(|(server, name, value, until)| {
                Ok(StoredChallenge {
                    server: ServerId::parse(&server).map_err(unavailable)?,
                    name,
                    value,
                    until: Timestamp::from_millis(u64::try_from(until).unwrap_or(0)),
                })
            })
            .collect()
    }
}
