//! `AllowanceStore` on Postgres (decision 0088). A take counts and writes in one transaction under an advisory lock
//! for the team and the kind, so two control planes taking at once never pass the allowance
//! (`specs/tla/Allowance.tla`, whose must-fail config is the count and the write as two steps).

use weft_domain::allowance::{Added, DAY};
use weft_domain::{TeamId, Timestamp};
use weft_ports::{AllowanceStore, AllowanceStoreError, Took};

use crate::{PgStores, millis, timestamp};

fn unavailable(error: impl std::fmt::Display) -> AllowanceStoreError {
    AllowanceStoreError::Unavailable(error.to_string())
}

impl AllowanceStore for PgStores {
    async fn take(
        &self,
        team: &TeamId,
        kind: Added,
        allowance: u32,
        now: Timestamp,
        id: &str,
    ) -> Result<Took, AllowanceStoreError> {
        let day = i64::try_from(DAY.as_millis()).map_err(unavailable)?;
        let since = millis(now).saturating_sub(day);
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('allowance:' || $1 || ':' || $2, 0))")
            .bind(team.as_str())
            .bind(kind.as_str())
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        // What left the day counts for nothing again: gone, so the table holds a day of each team's adds.
        sqlx::query("DELETE FROM allowance_taken WHERE team = $1 AND kind = $2 AND taken_at <= $3")
            .bind(team.as_str())
            .bind(kind.as_str())
            .bind(since)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let (taken, oldest): (i64, Option<i64>) = sqlx::query_as(
            "SELECT count(*), min(taken_at) FROM allowance_taken WHERE team = $1 AND kind = $2",
        )
        .bind(team.as_str())
        .bind(kind.as_str())
        .fetch_one(&mut *tx)
        .await
        .map_err(unavailable)?;
        if taken >= i64::from(allowance) {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(Took::Spent { oldest: oldest.map_or(now, timestamp) });
        }
        sqlx::query("INSERT INTO allowance_taken (id, team, kind, taken_at) VALUES ($1, $2, $3, $4)")
            .bind(id)
            .bind(team.as_str())
            .bind(kind.as_str())
            .bind(millis(now))
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(Took::Slot)
    }

    async fn give_back(&self, id: &str) -> Result<(), AllowanceStoreError> {
        sqlx::query("DELETE FROM allowance_taken WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }
}
