//! The deploys' builds that have ended, held until their deployments have ended with them (`JobQueue::untold`):
//! `untold_since` is set as the lease ends, in the same write, and cleared by `told`.

use weft_domain::{Job, JobId, Timestamp};
use weft_ports::{JobQueueError, UNTOLD_AFTER};

use super::{readable, unavailable};
use crate::{PgStores, millis};

impl PgStores {
    /// A row another control plane is handing out is passed by.
    pub(super) async fn untold_jobs(&self, now: Timestamp) -> Result<Vec<Job>, JobQueueError> {
        let after = i64::try_from(UNTOLD_AFTER.as_millis()).unwrap_or(i64::MAX);
        let rows = sqlx::query(concat!(
            "UPDATE jobs SET untold_since = $1 WHERE id IN (SELECT id FROM jobs WHERE untold_since <= $2 AND \
             state = 'failed' ORDER BY seq LIMIT 100 FOR UPDATE SKIP LOCKED) RETURNING ",
            columns!()
        ))
        .bind(millis(now))
        .bind(millis(now).saturating_sub(after))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(rows.iter().filter_map(readable).collect())
    }

    pub(super) async fn is_job_told(&self, id: &JobId) -> Result<bool, JobQueueError> {
        let untold: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM jobs WHERE id = $1 AND untold_since IS NOT NULL)",
        )
        .bind(id.as_str())
        .fetch_one(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(!untold)
    }

    pub(super) async fn job_told(&self, id: &JobId) -> Result<(), JobQueueError> {
        sqlx::query("UPDATE jobs SET untold_since = NULL WHERE id = $1")
            .bind(id.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }
}
