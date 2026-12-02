//! `ActivityStore` on Postgres: an append-only table, read newest first.

use weft_domain::{Activity, Timestamp};
use weft_ports::{ActivityStore, ActivityStoreError};

use crate::{PgStores, millis, timestamp};

fn unavailable(error: impl std::fmt::Display) -> ActivityStoreError {
    ActivityStoreError::Unavailable(error.to_string())
}

impl ActivityStore for PgStores {
    async fn record(&self, entry: Activity) -> Result<(), ActivityStoreError> {
        sqlx::query("INSERT INTO activity (at, by_whom, what, why, done) VALUES ($1, $2, $3, $4, $5)")
            .bind(millis(entry.at))
            .bind(&entry.by)
            .bind(&entry.what)
            .bind(&entry.why)
            .bind(entry.done)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    async fn recent_by(&self, by: &str, limit: usize) -> Result<Vec<Activity>, ActivityStoreError> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT at, by_whom, what, why, done FROM activity WHERE by_whom = $1 ORDER BY seq DESC LIMIT $2",
        )
        .bind(by)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(entries(rows))
    }

    async fn recent(&self, limit: usize) -> Result<Vec<Activity>, ActivityStoreError> {
        let rows: Vec<Row> =
            sqlx::query_as("SELECT at, by_whom, what, why, done FROM activity ORDER BY seq DESC LIMIT $1")
                .bind(i64::try_from(limit).unwrap_or(i64::MAX))
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(entries(rows))
    }
}

type Row = (i64, String, String, String, bool);

fn entries(rows: Vec<Row>) -> Vec<Activity> {
    rows.into_iter()
        .map(|(at, by, what, why, done)| Activity { at: at_of(at), by, what, why, done })
        .collect()
}

fn at_of(millis: i64) -> Timestamp {
    timestamp(millis)
}
