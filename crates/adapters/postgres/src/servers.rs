use weft_domain::{
    EnvTarget, Placement, ProjectId, ServerConnection, ServerId, ServerRecord, SshTarget, Timestamp,
};
use weft_ports::{ServerStore, ServerStoreError};

use crate::{PgStores, corrupt, millis, timestamp};

fn unavailable(error: impl std::fmt::Display) -> ServerStoreError {
    ServerStoreError::Unavailable(error.to_string())
}

/// The columns a connection is read from, as a macro so every query stays a literal `concat!` builds.
macro_rules! connection_columns {
    () => {
        "id, host, ssh_user, port, public_key, sealed_key, host_key, created_at"
    };
}

/// The columns a placement is read from.
macro_rules! placement_columns {
    () => {
        "project, environment, server, memory_mb, placed_at"
    };
}

type PlacementRow = (String, String, String, i64, i64);

fn placed(
    (project, environment, server, memory_mb, placed_at): PlacementRow,
) -> Result<Placement, ServerStoreError> {
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("placements", e));
    let environment = EnvTarget::ALL
        .into_iter()
        .find(|target| target.as_str() == environment)
        .ok_or_else(|| bad(&format!("no environment {environment}")))?;
    Ok(Placement {
        project: ProjectId::parse(&project).map_err(|e| bad(&e))?,
        environment,
        server: ServerId::parse(&server).map_err(|e| bad(&e))?,
        memory_mb: u64::try_from(memory_mb).map_err(|e| bad(&e))?,
        placed_at: timestamp(placed_at),
    })
}

/// Megabytes as Postgres keeps them; no server has more than `i64::MAX` of them.
fn megabytes(mb: u64) -> i64 {
    i64::try_from(mb).unwrap_or(i64::MAX)
}

type ConnectionRow = (String, String, String, i32, String, Vec<u8>, Option<String>, i64);

fn connection(
    (id, host, user, port, public_key, sealed_key, host_key, created_at): ConnectionRow,
) -> Result<ServerConnection, ServerStoreError> {
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("server_connections", e));
    Ok(ServerConnection {
        id: ServerId::parse(&id).map_err(|e| bad(&e))?,
        target: SshTarget::parse(&host, Some(&user), Some(&port.to_string())).map_err(|e| bad(&e))?,
        public_key,
        sealed_key,
        host_key,
        created_at: timestamp(created_at),
    })
}

impl ServerStore for PgStores {
    async fn seen(
        &self,
        server: &ServerId,
        agent_version: &str,
        memory_mb: Option<u64>,
        now: Timestamp,
    ) -> Result<(), ServerStoreError> {
        sqlx::query(
            "INSERT INTO servers (id, agent_version, first_seen, last_seen, memory_mb) VALUES ($1, $2, $3, $3, $4) \
             ON CONFLICT (id) DO UPDATE SET agent_version = EXCLUDED.agent_version, \
             last_seen = EXCLUDED.last_seen, memory_mb = EXCLUDED.memory_mb",
        )
        .bind(server.as_str())
        .bind(agent_version)
        .bind(millis(now))
        .bind(memory_mb.map(megabytes))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<ServerRecord>, ServerStoreError> {
        let rows: Vec<(String, String, i64, i64, Option<i64>)> = sqlx::query_as(
            "SELECT id, agent_version, first_seen, last_seen, memory_mb FROM servers ORDER BY id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter()
            .map(|(id, agent_version, first_seen, last_seen, memory_mb)| {
                Ok(ServerRecord {
                    id: ServerId::parse(&id).map_err(|e| unavailable(corrupt("servers", e)))?,
                    agent_version,
                    first_seen: timestamp(first_seen),
                    last_seen: timestamp(last_seen),
                    memory_mb: memory_mb.and_then(|mb| u64::try_from(mb).ok()),
                })
            })
            .collect()
    }

    async fn connect(&self, connection: ServerConnection) -> Result<(), ServerStoreError> {
        sqlx::query(concat!(
            "INSERT INTO server_connections (",
            connection_columns!(),
            ") VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"
        ))
        .bind(connection.id.as_str())
        .bind(&connection.target.host)
        .bind(&connection.target.user)
        .bind(i32::from(connection.target.port))
        .bind(&connection.public_key)
        .bind(&connection.sealed_key)
        .bind(&connection.host_key)
        .bind(millis(connection.created_at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn connections(&self) -> Result<Vec<ServerConnection>, ServerStoreError> {
        let rows: Vec<ConnectionRow> =
            sqlx::query_as(concat!("SELECT ", connection_columns!(), " FROM server_connections ORDER BY id"))
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        rows.into_iter().map(connection).collect()
    }

    async fn connection(&self, server: &ServerId) -> Result<Option<ServerConnection>, ServerStoreError> {
        let row: Option<ConnectionRow> = sqlx::query_as(concat!(
            "SELECT ",
            connection_columns!(),
            " FROM server_connections WHERE id = $1"
        ))
        .bind(server.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.map(connection).transpose()
    }

    async fn pin_host_key(&self, server: &ServerId, host_key: &str) -> Result<(), ServerStoreError> {
        sqlx::query("UPDATE server_connections SET host_key = $2 WHERE id = $1")
            .bind(server.as_str())
            .bind(host_key)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    async fn place(&self, placement: Placement) -> Result<Placement, ServerStoreError> {
        // Two statements, not one: the read must see a placement another transaction committed while the
        // insert waited on it, which a read in the same statement would not (it keeps the statement's snapshot).
        sqlx::query(
            "INSERT INTO placements (project, environment, server, memory_mb, placed_at) \
             VALUES ($1, $2, $3, $4, $5) ON CONFLICT (project, environment) DO NOTHING",
        )
        .bind(placement.project.as_str())
        .bind(placement.environment.as_str())
        .bind(placement.server.as_str())
        .bind(megabytes(placement.memory_mb))
        .bind(millis(placement.placed_at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        let row: PlacementRow = sqlx::query_as(concat!(
            "SELECT ",
            placement_columns!(),
            " FROM placements WHERE project = $1 AND environment = $2"
        ))
        .bind(placement.project.as_str())
        .bind(placement.environment.as_str())
        .fetch_one(&self.pool)
        .await
        .map_err(unavailable)?;
        placed(row)
    }

    async fn placements(&self) -> Result<Vec<Placement>, ServerStoreError> {
        let rows: Vec<PlacementRow> = sqlx::query_as(concat!(
            "SELECT ",
            placement_columns!(),
            " FROM placements ORDER BY project, environment"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter().map(placed).collect()
    }
}
