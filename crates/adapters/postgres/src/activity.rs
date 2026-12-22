//! `ActivityStore` on Postgres: an append-only table, each team's entries read newest first.

use sqlx::PgExecutor;
use weft_domain::{Activity, TeamId, Timestamp, without_nul};
use weft_ports::{ActivityStore, ActivityStoreError};

use crate::{PgStores, millis, timestamp};

fn unavailable(error: impl std::fmt::Display) -> ActivityStoreError {
    ActivityStoreError::Unavailable(error.to_string())
}

/// Writes `entry` in its team's log, through the pool or in a transaction with what it tells of.
pub(crate) async fn log(to: impl PgExecutor<'_>, entry: &Activity) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO activity (team, at, by_whom, what, why, done) VALUES ($1, $2, $3, $4, $5, $6)")
        .bind(entry.team.as_str())
        .bind(millis(entry.at))
        .bind(&entry.by)
        .bind(without_nul(&entry.what))
        .bind(without_nul(&entry.why))
        .bind(entry.done)
        .execute(to)
        .await?;
    Ok(())
}

impl ActivityStore for PgStores {
    async fn record(&self, entry: Activity) -> Result<(), ActivityStoreError> {
        log(&self.pool, &entry).await.map_err(unavailable)
    }

    async fn recent_by(
        &self,
        team: &TeamId,
        by: &str,
        limit: usize,
    ) -> Result<Vec<Activity>, ActivityStoreError> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT team, at, by_whom, what, why, done FROM activity WHERE team = $1 AND by_whom = $2 \
             ORDER BY seq DESC LIMIT $3",
        )
        .bind(team.as_str())
        .bind(by)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(entries(rows))
    }

    async fn recent_done_and_not(
        &self,
        team: &TeamId,
        limit: usize,
    ) -> Result<Vec<Activity>, ActivityStoreError> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT team, at, by_whom, what, why, done FROM ( \
             (SELECT * FROM activity WHERE team = $1 AND done ORDER BY seq DESC LIMIT $2) UNION ALL \
             (SELECT * FROM activity WHERE team = $1 AND NOT done ORDER BY seq DESC LIMIT $2)) AS both_kinds \
             ORDER BY seq DESC",
        )
        .bind(team.as_str())
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(entries(rows))
    }

    async fn recent(&self, team: &TeamId, limit: usize) -> Result<Vec<Activity>, ActivityStoreError> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT team, at, by_whom, what, why, done FROM activity WHERE team = $1 ORDER BY seq DESC LIMIT $2",
        )
        .bind(team.as_str())
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(entries(rows))
    }
}

type Row = (String, i64, String, String, String, bool);

fn entries(rows: Vec<Row>) -> Vec<Activity> {
    crate::readable(rows, |(team, at, by, what, why, done)| {
        let team = TeamId::parse(&team).map_err(|e| crate::corrupt("activity", &e))?;
        Ok::<_, String>(Activity { team, at: at_of(at), by, what, why, done })
    })
}

fn at_of(millis: i64) -> Timestamp {
    timestamp(millis)
}
