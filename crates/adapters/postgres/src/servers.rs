use std::collections::BTreeSet;

use weft_domain::{
    AgentReport, ConnectionKey, Placement, ProjectId, ServerConnection, ServerId, ServerLabel, ServerRecord,
    SshTarget, Standing, TeamId, Timestamp, without_nul,
};
use weft_ports::{ServerStore, ServerStoreError};

use crate::pool::megabytes;
use crate::server_rows::{ServerRow, record, server_columns};
use crate::{PgStores, corrupt, millis, timestamp};

pub(crate) fn unavailable(error: impl std::fmt::Display) -> ServerStoreError {
    ServerStoreError::Unavailable(error.to_string())
}

/// The columns a connection is read from, as a macro so every query stays a literal `concat!` builds.
macro_rules! connection_columns {
    () => {
        "id, team, host, ssh_user, port, public_key, sealed_key, host_key, created_at"
    };
}

type ConnectionRow =
    (String, String, String, String, i32, Option<String>, Option<Vec<u8>>, Option<String>, i64);

fn connection(
    (id, team, host, user, port, public_key, sealed_key, host_key, created_at): ConnectionRow,
) -> Result<ServerConnection, ServerStoreError> {
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("server_connections", e));
    let key = match (public_key, sealed_key) {
        (Some(public_key), Some(sealed_key)) => Some(ConnectionKey { public_key, sealed_key }),
        (None, None) => None,
        _ => return Err(bad(&"one half of its SSH key without the other")),
    };
    Ok(ServerConnection {
        id: ServerId::parse(&id).map_err(|e| bad(&e))?,
        team: TeamId::parse(&team).map_err(|e| bad(&e))?,
        target: SshTarget::parse(&host, Some(&user), Some(&port.to_string())).map_err(|e| bad(&e))?,
        key,
        host_key,
        created_at: timestamp(created_at),
    })
}

impl ServerStore for PgStores {
    /// One upsert: a known server is updated only if it is the same team's, so another team's agent changes
    /// nothing and is told so. When its bucket went away is kept from the row while the call says it still is,
    /// and since when it says its address and its router's key as `Held::after` has it.
    async fn seen(
        &self,
        server: &ServerId,
        team: &TeamId,
        report: &AgentReport,
        now: Timestamp,
    ) -> Result<bool, ServerStoreError> {
        let done = sqlx::query(
            "INSERT INTO servers (id, team, agent_version, first_seen, last_seen, memory_mb, address, updates_itself, \
             router_down, edge_ready, cpus, builds_ahead, router_key, plain_processes, takes_spreads, bucket_away_since, \
             bucket_away_why, address_held, address_since, router_key_held, router_key_since) \
             VALUES ($1, $2, $3, $4, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $15, \
             CASE WHEN $14::text IS NULL THEN NULL ELSE $4 END, $14, \
             $6, CASE WHEN $6::text IS NULL THEN NULL ELSE $4 END, \
             $12, CASE WHEN $12::text IS NULL THEN NULL ELSE $4 END) \
             ON CONFLICT (id) DO UPDATE SET agent_version = EXCLUDED.agent_version, \
             last_seen = EXCLUDED.last_seen, memory_mb = EXCLUDED.memory_mb, cpus = EXCLUDED.cpus, \
             address = EXCLUDED.address, \
             updates_itself = EXCLUDED.updates_itself, router_down = EXCLUDED.router_down, \
             edge_ready = EXCLUDED.edge_ready, builds_ahead = EXCLUDED.builds_ahead, \
             router_key = EXCLUDED.router_key, plain_processes = EXCLUDED.plain_processes, \
             takes_spreads = EXCLUDED.takes_spreads, \
             bucket_away_since = CASE WHEN EXCLUDED.bucket_away_why IS NULL THEN NULL \
             ELSE COALESCE(servers.bucket_away_since, EXCLUDED.bucket_away_since) END, \
             bucket_away_why = EXCLUDED.bucket_away_why, \
             address_since = CASE \
             WHEN EXCLUDED.address IS NULL OR EXCLUDED.address = servers.address_held THEN servers.address_since \
             WHEN servers.address_held IS NULL AND EXCLUDED.address = servers.address THEN servers.first_seen \
             ELSE EXCLUDED.last_seen END, \
             address_held = COALESCE(EXCLUDED.address, servers.address_held), \
             router_key_since = CASE \
             WHEN EXCLUDED.router_key IS NULL OR EXCLUDED.router_key = servers.router_key_held \
             THEN servers.router_key_since \
             WHEN servers.router_key_held IS NULL AND EXCLUDED.router_key = servers.router_key \
             THEN servers.first_seen \
             ELSE EXCLUDED.last_seen END, \
             router_key_held = COALESCE(EXCLUDED.router_key, servers.router_key_held) \
             WHERE servers.team = EXCLUDED.team",
        )
        .bind(server.as_str())
        .bind(team.as_str())
        .bind(without_nul(report.agent_version.as_str()))
        .bind(millis(now))
        .bind(report.memory_mb.map(megabytes))
        .bind(report.address.map(|a| a.to_string()))
        .bind(report.updates_itself)
        .bind(report.router_down)
        .bind(report.edge_ready)
        .bind(report.cpus.map(|cpus| i32::try_from(cpus).unwrap_or(i32::MAX)))
        .bind(report.builds_ahead)
        .bind(&report.router_key)
        .bind(report.plain_processes)
        .bind(report.bucket_away.clone().map(without_nul))
        .bind(report.takes_spreads)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(done.rows_affected() == 1)
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<ServerRecord>, ServerStoreError> {
        let rows: Vec<ServerRow> = sqlx::query_as(concat!(
            "SELECT ",
            server_columns!(),
            " FROM servers WHERE team = $1 ORDER BY id"
        ))
        .bind(team.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter().map(record).collect()
    }

    async fn fleet(&self, since: Timestamp) -> Result<Vec<ServerRecord>, ServerStoreError> {
        let rows: Vec<ServerRow> = sqlx::query_as(concat!(
            "SELECT ",
            server_columns!(),
            " FROM servers WHERE last_seen >= $1 AND standing <> $2 ORDER BY id"
        ))
        .bind(millis(since))
        .bind(Standing::Retired.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter().map(record).collect()
    }

    async fn retired(&self, server: &ServerId) -> Result<bool, ServerStoreError> {
        let standing: Option<String> = sqlx::query_scalar("SELECT standing FROM servers WHERE id = $1")
            .bind(server.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(standing.as_deref() == Some(Standing::Retired.as_str()))
    }

    async fn team_of(&self, server: &ServerId) -> Result<Option<TeamId>, ServerStoreError> {
        let team: Option<String> = sqlx::query_scalar("SELECT team FROM servers WHERE id = $1")
            .bind(server.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;
        team.map(|team| TeamId::parse(&team).map_err(|e| unavailable(corrupt("servers", e)))).transpose()
    }

    async fn connect(&self, connection: ServerConnection) -> Result<(), ServerStoreError> {
        sqlx::query(concat!(
            "INSERT INTO server_connections (",
            connection_columns!(),
            ") VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)"
        ))
        .bind(connection.id.as_str())
        .bind(connection.team.as_str())
        .bind(&connection.target.host)
        .bind(&connection.target.user)
        .bind(i32::from(connection.target.port))
        .bind(connection.key.as_ref().map(|key| &key.public_key))
        .bind(connection.key.as_ref().map(|key| &key.sealed_key))
        .bind(&connection.host_key)
        .bind(millis(connection.created_at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn connections(&self, team: &TeamId) -> Result<Vec<ServerConnection>, ServerStoreError> {
        let rows: Vec<ConnectionRow> = sqlx::query_as(concat!(
            "SELECT ",
            connection_columns!(),
            " FROM server_connections WHERE team = $1 ORDER BY id"
        ))
        .bind(team.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter().map(connection).collect()
    }

    async fn connection(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> Result<Option<ServerConnection>, ServerStoreError> {
        let row: Option<ConnectionRow> = sqlx::query_as(concat!(
            "SELECT ",
            connection_columns!(),
            " FROM server_connections WHERE id = $1 AND team = $2"
        ))
        .bind(server.as_str())
        .bind(team.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.map(connection).transpose()
    }

    async fn disconnect(&self, team: &TeamId, server: &ServerId) -> Result<bool, ServerStoreError> {
        let done = sqlx::query("DELETE FROM server_connections WHERE id = $1 AND team = $2")
            .bind(server.as_str())
            .bind(team.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(done.rows_affected() == 1)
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

    /// One conditional update: the key is replaced only while the row still holds `from`'s public half.
    async fn swap_key(
        &self,
        team: &TeamId,
        server: &ServerId,
        from: Option<&str>,
        to: Option<ConnectionKey>,
    ) -> Result<bool, ServerStoreError> {
        let done = sqlx::query(
            "UPDATE server_connections SET public_key = $4, sealed_key = $5 \
             WHERE id = $1 AND team = $2 AND public_key IS NOT DISTINCT FROM $3",
        )
        .bind(server.as_str())
        .bind(team.as_str())
        .bind(from)
        .bind(to.as_ref().map(|key| &key.public_key))
        .bind(to.as_ref().map(|key| &key.sealed_key))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(done.rows_affected() == 1)
    }

    async fn place(&self, placement: Placement) -> Result<Option<Placement>, ServerStoreError> {
        crate::pool::place(self, placement).await
    }

    async fn stand(
        &self,
        server: &ServerId,
        from: Standing,
        to: Standing,
        keep_one_active: bool,
    ) -> Result<bool, ServerStoreError> {
        crate::pool::stand(self, server, from, to, keep_one_active).await
    }

    async fn label(
        &self,
        team: &TeamId,
        server: &ServerId,
        labels: BTreeSet<ServerLabel>,
    ) -> Result<bool, ServerStoreError> {
        let text: Vec<&str> = labels.iter().map(ServerLabel::as_str).collect();
        let changed = sqlx::query("UPDATE servers SET labels = $2 WHERE id = $1 AND team = $3")
            .bind(server.as_str())
            .bind(text.join(","))
            .bind(team.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(changed.rows_affected() > 0)
    }

    async fn retire(&self, server: &ServerId) -> Result<bool, ServerStoreError> {
        crate::pool::retire(self, server).await
    }

    /// One insert-if-absent: an agent's first call (`seen`, an upsert on the same key) and this cannot both
    /// make the record; whichever comes second finds it there.
    async fn bury(&self, server: &ServerId, team: &TeamId, now: Timestamp) -> Result<bool, ServerStoreError> {
        let done = sqlx::query(
            "INSERT INTO servers (id, team, agent_version, first_seen, last_seen, standing) \
             VALUES ($1, $3, '', $2, 0, 'retired') ON CONFLICT (id) DO NOTHING",
        )
        .bind(server.as_str())
        .bind(millis(now))
        .bind(team.as_str())
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(done.rows_affected() == 1)
    }

    async fn placements(&self) -> Result<Vec<Placement>, ServerStoreError> {
        crate::pool::placements(self).await
    }

    async fn placements_of(&self, projects: &[ProjectId]) -> Result<Vec<Placement>, ServerStoreError> {
        crate::pool::placements_of(self, projects).await
    }

    /// One conditional update, judged against `last_seen` as the row holds it: an agent's call in between makes it
    /// change nothing.
    async fn went_offline(
        &self,
        server: &ServerId,
        cutoff: Timestamp,
    ) -> Result<Option<Timestamp>, ServerStoreError> {
        let last: Option<i64> = sqlx::query_scalar(
            "UPDATE servers SET offline_since = last_seen \
             WHERE id = $1 AND offline_since IS NULL AND standing <> 'retired' AND last_seen <= $2 \
             RETURNING last_seen",
        )
        .bind(server.as_str())
        .bind(millis(cutoff))
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(last.map(timestamp))
    }

    /// One conditional update, judged against what the row says the team was told: the agent's calls since the
    /// failure was judged leave it as it is.
    async fn failed(
        &self,
        server: &ServerId,
        last: Timestamp,
    ) -> Result<Option<Timestamp>, ServerStoreError> {
        let since: Option<Option<i64>> = sqlx::query_scalar(
            "UPDATE servers SET offline_since = $2 \
             WHERE id = $1 AND offline_since IS NULL AND standing <> 'retired' \
             RETURNING offline_since",
        )
        .bind(server.as_str())
        .bind(millis(last))
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(since.flatten().map(timestamp))
    }

    /// The row locked as it is read, so what it held is returned by the one update that cleared it.
    async fn came_back(
        &self,
        server: &ServerId,
        cutoff: Timestamp,
    ) -> Result<Option<Timestamp>, ServerStoreError> {
        let since: Option<Option<i64>> = sqlx::query_scalar(
            "UPDATE servers AS s SET offline_since = NULL \
             FROM (SELECT id, offline_since FROM servers WHERE id = $1 FOR UPDATE) AS old \
             WHERE s.id = old.id AND s.offline_since IS NOT NULL AND s.last_seen > $2 \
             AND s.last_seen > s.offline_since \
             RETURNING old.offline_since",
        )
        .bind(server.as_str())
        .bind(millis(cutoff))
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(since.flatten().map(timestamp))
    }
}

#[cfg(test)]
#[path = "servers_tests.rs"]
mod tests;
