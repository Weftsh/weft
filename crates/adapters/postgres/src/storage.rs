//! Each team's own bucket connection (decision 0046): one row per team, replaced by an upsert, its secret kept
//! sealed as the control plane sealed it.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::{BucketPlace, StorageConnection, TeamId, Timestamp};
use weft_ports::{ConnectionOfEach, StorageStore, StorageStoreError};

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

/// A team's bucket.
pub(crate) const OF_TEAM: &str = "SELECT team, endpoint, region, bucket, prefix, access_key, sealed_secret, connected_at \
     FROM storage_connections WHERE team = $1";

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
        let row: Option<Row> = sqlx::query_as(OF_TEAM)
            .bind(team.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;
        row.map(read).transpose()
    }

    async fn connections_of(&self, teams: &[TeamId]) -> Result<ConnectionOfEach, StorageStoreError> {
        let ids: Vec<&str> = teams.iter().map(TeamId::as_str).collect();
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT team, endpoint, region, bucket, prefix, access_key, sealed_secret, connected_at \
             FROM storage_connections WHERE team = ANY($1)",
        )
        .bind(&ids)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        let mut kept: BTreeMap<String, Row> = rows.into_iter().map(|row| (row.0.clone(), row)).collect();
        let asked: BTreeSet<&TeamId> = teams.iter().collect();
        let each = asked.into_iter().map(|team| {
            // Not left out as an unread row of a list is: that would say the team has none.
            (team.clone(), kept.remove(team.as_str()).map(read).transpose())
        });
        Ok(each.collect())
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

#[cfg(test)]
mod tests {
    use weft_testkit::storage_store::connection;

    use super::*;
    use crate::tests::{fresh, run};

    /// `connected` names the team all the same.
    #[test]
    fn a_bucket_that_does_not_read_back_is_neither_a_bucket_nor_none_and_costs_no_other_team() {
        run(async {
            let (stores, ()) = fresh().await;
            let kept = connection("team_b", "acme-weft", None);
            stores.connect(connection("team_a", "globex", None)).await.unwrap();
            stores.connect(kept.clone()).await.unwrap();
            let moon = "UPDATE storage_connections SET endpoint = 'the moon', sealed_secret = 'sealed-one' \
                        WHERE team = $1";
            sqlx::query(moon).bind("team_a").execute(&stores.pool).await.unwrap();
            let teams = ["team_a", "team_b", "team_c"].map(|team| TeamId::parse(team).unwrap());
            assert_eq!(stores.connected().await.unwrap(), teams[..2]);
            let each = stores.connections_of(&teams).await.unwrap();
            assert_eq!((&each[&teams[1]], &each[&teams[2]]), (&Ok(Some(kept)), &Ok(None)));
            let unread = stores.connection(&teams[0]).await.unwrap_err();
            assert_eq!(each[&teams[0]], Err(unread.clone()), "as its own read says");
            let said = unread.to_string();
            assert!(said.contains("a row in `storage_connections` does not read back"), "{said}");
            assert!(!said.contains("sealed") && !said.contains("AKIA"), "{said}");
        });
    }
}
