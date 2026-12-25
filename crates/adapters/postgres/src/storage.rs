//! Each team's own bucket connection (decision 0046): one row per team, replaced by an upsert, its secret kept
//! sealed as the control plane sealed it.

use weft_domain::{BucketPlace, StorageConnection, TeamId, Timestamp};
use weft_ports::{StorageStore, StorageStoreError};

use crate::{PgStores, corrupt, readable};

type Row = (String, String, String, String, String, String, Vec<u8>, i64);

fn unavailable(error: impl std::fmt::Display) -> StorageStoreError {
    StorageStoreError::Unavailable(error.to_string())
}

fn read(
    (team, endpoint, region, bucket, prefix, access_key, sealed_secret, connected_at): Row,
) -> Result<StorageConnection, StorageStoreError> {
    let bad = |what: &dyn std::fmt::Display| unavailable(corrupt("storage_connections", what));
    let place = BucketPlace::parse(&endpoint, &region, &bucket, Some(&prefix)).map_err(|e| bad(&e))?;
    let connected_at =
        u64::try_from(connected_at).map_err(|_| bad(&format!("connected_at {connected_at}")))?;
    Ok(StorageConnection {
        team: TeamId::parse(&team).map_err(|e| bad(&e))?,
        place,
        access_key,
        sealed_secret,
        connected_at: Timestamp::from_millis(connected_at),
    })
}

impl StorageStore for PgStores {
    async fn connect(&self, connection: StorageConnection) -> Result<(), StorageStoreError> {
        let at = i64::try_from(connection.connected_at.as_millis())
            .map_err(|_| unavailable("the time is beyond what Postgres keeps"))?;
        let place = &connection.place;
        sqlx::query(
            "INSERT INTO storage_connections \
             (team, endpoint, region, bucket, prefix, access_key, sealed_secret, connected_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (team) DO UPDATE SET endpoint = $2, region = $3, bucket = $4, prefix = $5, \
             access_key = $6, sealed_secret = $7, connected_at = $8",
        )
        .bind(connection.team.as_str())
        .bind(&place.endpoint)
        .bind(&place.region)
        .bind(&place.bucket)
        .bind(&place.prefix)
        .bind(&connection.access_key)
        .bind(&connection.sealed_secret)
        .bind(at)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn connection(&self, team: &TeamId) -> Result<Option<StorageConnection>, StorageStoreError> {
        let row: Option<Row> = sqlx::query_as(
            "SELECT team, endpoint, region, bucket, prefix, access_key, sealed_secret, connected_at \
             FROM storage_connections WHERE team = $1",
        )
        .bind(team.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.map(read).transpose()
    }

    async fn disconnect(&self, team: &TeamId) -> Result<bool, StorageStoreError> {
        let done = sqlx::query("DELETE FROM storage_connections WHERE team = $1")
            .bind(team.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(done.rows_affected() > 0)
    }

    async fn connected(&self) -> Result<Vec<TeamId>, StorageStoreError> {
        let teams: Vec<(String,)> = sqlx::query_as("SELECT team FROM storage_connections ORDER BY team")
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(readable(teams, |(team,)| TeamId::parse(&team).map_err(|e| corrupt("storage_connections", e))))
    }
}
