//! `IdempotencyStore` on Postgres (decision 0031). Taking a key is one `INSERT … ON CONFLICT DO UPDATE`,
//! which changes the row there only where it has expired: of any number of requests racing for a free key, the one whose
//! row went in has it (`specs/tla/Idempotency.tla`).

use std::collections::BTreeSet;

use weft_domain::Timestamp;
use weft_ports::{IdempotencyStore, IdempotencyStoreError, Taken};

use crate::{PgStores, millis};

/// The key first, and only then the caller's other expired records, but for those another request holds: a statement that
/// waited for one of those while it held its own could wait for one that waits for it.
pub(crate) const TAKE: &str = "WITH taken AS (INSERT INTO idempotency_keys AS held (scope, key, fingerprint, taken_at) \
     VALUES ($1, $2, $3, $4) ON CONFLICT (scope, key) DO UPDATE SET fingerprint = excluded.fingerprint, \
     taken_at = excluded.taken_at, status = NULL, body = NULL WHERE held.taken_at < $5 RETURNING 1), \
     expired AS MATERIALIZED (SELECT key AS expired_key FROM idempotency_keys \
     WHERE (SELECT count(*) FROM taken) >= 0 AND scope = $1 AND taken_at < $5 AND key <> $2 \
     FOR UPDATE SKIP LOCKED), \
     tidied AS (DELETE FROM idempotency_keys USING expired WHERE scope = $1 AND key = expired_key) \
     SELECT count(*) FROM taken";

pub(crate) const ANSWER: &str =
    "UPDATE idempotency_keys SET status = $3, body = $4 WHERE scope = $1 AND key = $2";

fn unavailable(error: impl std::fmt::Display) -> IdempotencyStoreError {
    IdempotencyStoreError::Unavailable(error.to_string())
}

/// Whether Postgres refused a statement to end a deadlock (`deadlock_detected`).
fn deadlocked(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db) if db.code().as_deref() == Some("40P01"))
}

impl IdempotencyStore for PgStores {
    async fn take(
        &self,
        scope: &str,
        key: &str,
        fingerprint: &str,
        now: Timestamp,
        expired_before: Timestamp,
    ) -> Result<Taken, IdempotencyStoreError> {
        let statement = || {
            sqlx::query_scalar::<_, i64>(TAKE)
                .bind(scope)
                .bind(key)
                .bind(fingerprint)
                .bind(millis(now))
                .bind(millis(expired_before))
                .fetch_one(&self.pool)
        };
        // `SKIP LOCKED` still waits for a row updated since the statement began, so it can meet the sweep in a deadlock.
        // Nothing stands of a statement that was refused: it is run once more.
        let taken = match statement().await {
            Err(error) if deadlocked(&error) => statement().await,
            first => first,
        }
        .map_err(unavailable)?;
        if taken == 1 {
            return Ok(Taken::Fresh);
        }
        let row: Option<(String, Option<i32>, Option<Vec<u8>>)> = sqlx::query_as(
            "SELECT fingerprint, status, body FROM idempotency_keys WHERE scope = $1 AND key = $2",
        )
        .bind(scope)
        .bind(key)
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        // Gone since the insert lost (its holder gave it back): still someone else's moment, so in flight.
        Ok(match row {
            Some((fingerprint, Some(status), Some(sealed_body))) => Taken::Answered {
                fingerprint,
                status: u16::try_from(status).map_err(unavailable)?,
                sealed_body,
            },
            _ => Taken::InFlight,
        })
    }

    async fn taken(
        &self,
        scope: &str,
        keys: &[String],
        expired_before: Timestamp,
    ) -> Result<BTreeSet<String>, IdempotencyStoreError> {
        let taken: Vec<String> = sqlx::query_scalar(
            "SELECT key FROM idempotency_keys WHERE scope = $1 AND key = ANY($2) AND taken_at >= $3",
        )
        .bind(scope)
        .bind(keys)
        .bind(millis(expired_before))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(taken.into_iter().collect())
    }

    async fn answer(
        &self,
        scope: &str,
        key: &str,
        status: u16,
        sealed_body: Vec<u8>,
    ) -> Result<(), IdempotencyStoreError> {
        sqlx::query(ANSWER)
            .bind(scope)
            .bind(key)
            .bind(i32::from(status))
            .bind(sealed_body)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    async fn give_back(&self, scope: &str, key: &str) -> Result<(), IdempotencyStoreError> {
        sqlx::query("DELETE FROM idempotency_keys WHERE scope = $1 AND key = $2 AND status IS NULL")
            .bind(scope)
            .bind(key)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    async fn forget_before(&self, at: Timestamp) -> Result<u64, IdempotencyStoreError> {
        let forgotten = sqlx::query("DELETE FROM idempotency_keys WHERE taken_at < $1")
            .bind(millis(at))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(forgotten.rows_affected())
    }
}
