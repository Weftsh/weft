use weft_domain::{ServerId, ServerRecord, Timestamp};
use weft_ports::{ServerStore, ServerStoreError};

use crate::{PgStores, corrupt, millis, timestamp};

fn unavailable(error: impl std::fmt::Display) -> ServerStoreError {
    ServerStoreError::Unavailable(error.to_string())
}

impl ServerStore for PgStores {
    async fn seen(
        &self,
        server: &ServerId,
        agent_version: &str,
        now: Timestamp,
    ) -> Result<(), ServerStoreError> {
        sqlx::query(
            "INSERT INTO servers (id, agent_version, first_seen, last_seen) VALUES ($1, $2, $3, $3) \
             ON CONFLICT (id) DO UPDATE SET agent_version = EXCLUDED.agent_version, last_seen = EXCLUDED.last_seen",
        )
        .bind(server.as_str())
        .bind(agent_version)
        .bind(millis(now))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<ServerRecord>, ServerStoreError> {
        let rows: Vec<(String, String, i64, i64)> =
            sqlx::query_as("SELECT id, agent_version, first_seen, last_seen FROM servers ORDER BY id")
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        rows.into_iter()
            .map(|(id, agent_version, first_seen, last_seen)| {
                Ok(ServerRecord {
                    id: ServerId::parse(&id).map_err(|e| unavailable(corrupt("servers", e)))?,
                    agent_version,
                    first_seen: timestamp(first_seen),
                    last_seen: timestamp(last_seen),
                })
            })
            .collect()
    }
}
