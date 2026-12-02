//! `CloudStore` on Postgres: each team's accounts, one per provider, and the servers created in them.

use weft_domain::{CloudAccount, CloudKind, CloudServer, ScalingMode, ServerId, TeamId};
use weft_ports::{CloudStore, CloudStoreError};

use crate::{PgStores, corrupt, millis, timestamp};

fn unavailable(error: impl std::fmt::Display) -> CloudStoreError {
    CloudStoreError::Unavailable(error.to_string())
}

fn kind(text: &str, table: &str) -> Result<CloudKind, CloudStoreError> {
    CloudKind::parse(text).map_err(|e| unavailable(corrupt(table, &e)))
}

fn team(text: &str, table: &str) -> Result<TeamId, CloudStoreError> {
    TeamId::parse(text).map_err(|e| unavailable(corrupt(table, &e)))
}

type AccountRow = (String, String, String, i32, Vec<u8>, i64, String);

/// Held for the length of a reservation's transaction, so two reservations never both count the same room
/// under a limit (a count and an insert are not atomic on their own).
const RESERVATIONS: i64 = 0x7765_6674_706f_6f6c;
type ServerRow = (String, String, String, String, String, i64);

impl CloudStore for PgStores {
    async fn connect(&self, account: CloudAccount) -> Result<(), CloudStoreError> {
        sqlx::query(
            "INSERT INTO team_cloud_accounts (team, provider, region, max_servers, sealed_token, created_at, \
             scaling) VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (team, provider) DO UPDATE SET region = $3, \
             max_servers = $4, sealed_token = $5, created_at = $6, scaling = $7",
        )
        .bind(account.team.as_str())
        .bind(account.kind.as_str())
        .bind(&account.region)
        .bind(i32::try_from(account.max_servers).unwrap_or(i32::MAX))
        .bind(&account.sealed_token)
        .bind(millis(account.created_at))
        .bind(account.scaling.as_str())
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn accounts(&self, team_id: &TeamId) -> Result<Vec<CloudAccount>, CloudStoreError> {
        let rows: Vec<AccountRow> = sqlx::query_as(
            "SELECT team, provider, region, max_servers, sealed_token, created_at, scaling FROM \
             team_cloud_accounts WHERE team = $1 ORDER BY provider",
        )
        .bind(team_id.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter()
            .map(|(owner, provider, region, max_servers, sealed_token, created_at, scaling)| {
                Ok(CloudAccount {
                    team: team(&owner, "team_cloud_accounts")?,
                    kind: kind(&provider, "team_cloud_accounts")?,
                    region,
                    max_servers: u32::try_from(max_servers).unwrap_or(0),
                    scaling: ScalingMode::parse(&scaling).ok_or_else(|| {
                        unavailable(corrupt("team_cloud_accounts", format!("scaling {scaling}")))
                    })?,
                    sealed_token,
                    created_at: timestamp(created_at),
                })
            })
            .collect()
    }

    async fn teams(&self) -> Result<Vec<TeamId>, CloudStoreError> {
        let rows: Vec<(String,)> =
            sqlx::query_as("SELECT DISTINCT team FROM team_cloud_accounts ORDER BY team")
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        rows.into_iter().map(|(owner,)| team(&owner, "team_cloud_accounts")).collect()
    }

    async fn disconnect(&self, team_id: &TeamId, kind: CloudKind) -> Result<bool, CloudStoreError> {
        let gone = sqlx::query("DELETE FROM team_cloud_accounts WHERE team = $1 AND provider = $2")
            .bind(team_id.as_str())
            .bind(kind.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(gone.rows_affected() > 0)
    }

    async fn reserve(&self, server: CloudServer, max: u32) -> Result<bool, CloudStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(RESERVATIONS)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let (kept,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM cloud_servers WHERE team = $1 AND provider = $2")
                .bind(server.team.as_str())
                .bind(server.kind.as_str())
                .fetch_one(&mut *tx)
                .await
                .map_err(unavailable)?;
        if kept >= i64::from(max) {
            tx.commit().await.map_err(unavailable)?;
            return Ok(false);
        }
        sqlx::query(
            "INSERT INTO cloud_servers (id, team, provider, machine, region, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(server.id.as_str())
        .bind(server.team.as_str())
        .bind(server.kind.as_str())
        .bind(&server.machine)
        .bind(&server.region)
        .bind(millis(server.created_at))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(true)
    }

    async fn set_scaling(
        &self,
        team_id: &TeamId,
        kind: CloudKind,
        mode: ScalingMode,
    ) -> Result<bool, CloudStoreError> {
        let changed =
            sqlx::query("UPDATE team_cloud_accounts SET scaling = $3 WHERE team = $1 AND provider = $2")
                .bind(team_id.as_str())
                .bind(kind.as_str())
                .bind(mode.as_str())
                .execute(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(changed.rows_affected() > 0)
    }

    /// Fills in the provider's id only of a server its own team reserved.
    async fn created(&self, server: CloudServer) -> Result<(), CloudStoreError> {
        sqlx::query(
            "INSERT INTO cloud_servers (id, team, provider, machine, region, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (id) DO UPDATE SET machine = EXCLUDED.machine WHERE cloud_servers.team = EXCLUDED.team",
        )
        .bind(server.id.as_str())
        .bind(server.team.as_str())
        .bind(server.kind.as_str())
        .bind(&server.machine)
        .bind(&server.region)
        .bind(millis(server.created_at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn servers(&self, team_id: &TeamId) -> Result<Vec<CloudServer>, CloudStoreError> {
        let rows: Vec<ServerRow> = sqlx::query_as(
            "SELECT id, team, provider, machine, region, created_at FROM cloud_servers WHERE team = $1 ORDER BY id",
        )
        .bind(team_id.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter()
            .map(|(id, owner, provider, machine, region, created_at)| {
                Ok(CloudServer {
                    id: ServerId::parse(&id).map_err(|e| unavailable(corrupt("cloud_servers", &e)))?,
                    team: team(&owner, "cloud_servers")?,
                    kind: kind(&provider, "cloud_servers")?,
                    machine,
                    region,
                    created_at: timestamp(created_at),
                })
            })
            .collect()
    }

    async fn forget(&self, team_id: &TeamId, server: &ServerId) -> Result<bool, CloudStoreError> {
        let gone = sqlx::query("DELETE FROM cloud_servers WHERE id = $1 AND team = $2")
            .bind(server.as_str())
            .bind(team_id.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(gone.rows_affected() > 0)
    }
}
