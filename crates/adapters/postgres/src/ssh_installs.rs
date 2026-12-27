//! The installs over SSH of each server, in `ssh_installs`, and giving its key up by them (decision 0251). Beginning an
//! install and giving a key up both take the lock on the connection's row first, as the install is a row elsewhere.

use sqlx::{Postgres, Transaction};
use weft_domain::connect::INSTALL_RUNS_AT_MOST;
use weft_domain::{ServerConnection, ServerId, Timestamp};
use weft_ports::{InstallBegun, ServerStoreError, SshInstallStore};

use crate::servers::{ConnectionRow, connection, connection_columns, stamped, unavailable};
use crate::{PgStores, corrupt, millis, readable};

/// `ServerConnection::key_due` of the connection `c`. An install that began at `$1` or before and never said how it ended
/// runs no more.
macro_rules! due {
    () => {
        "c.public_key IS NOT NULL AND NOT c.keep_key AND EXISTS ( \
           SELECT 1 FROM install_keys k WHERE k.server = c.id AND k.team = c.team AND k.sealed > c.key_mark \
           AND NOT EXISTS (SELECT 1 FROM ssh_installs i WHERE i.server = c.id AND ( \
             (i.worked IS NULL AND i.began_at > $1) \
             OR (i.stamp = (SELECT MAX(stamp) FROM ssh_installs WHERE server = c.id) \
                 AND (k.sealed < i.stamp OR (k.sealed = i.stamp AND i.worked IS NOT TRUE))))))"
    };
}

/// An install that began then or before, and has not said how it ended, counts as failed at `now`.
fn overdue(now: Timestamp) -> i64 {
    millis(now.minus(INSTALL_RUNS_AT_MOST))
}

impl SshInstallStore for PgStores {
    /// One statement: the update takes the row's lock, and changes and writes nothing unless the key read is held then.
    async fn begin_install(&self, install: InstallBegun<'_>) -> Result<bool, ServerStoreError> {
        let begun = sqlx::query(
            "WITH held AS ( \
               UPDATE server_connections SET keep_key = keep_key OR $4 WHERE id = $1 AND public_key = $3 RETURNING id), \
             older AS ( \
               DELETE FROM ssh_installs WHERE server IN (SELECT id FROM held) AND stamp < $2 AND worked IS NOT NULL) \
             INSERT INTO ssh_installs (server, stamp, began_at) SELECT id, $2, $5 FROM held",
        )
        .bind(install.server.as_str())
        .bind(stamped(install.stamp))
        .bind(install.public_key)
        .bind(install.keep_key)
        .bind(millis(install.at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(begun.rows_affected() == 1)
    }

    async fn end_install(&self, server: &ServerId, stamp: u64, worked: bool) -> Result<(), ServerStoreError> {
        sqlx::query(
            "UPDATE ssh_installs SET worked = $3 WHERE server = $1 AND stamp = $2 AND worked IS NULL",
        )
        .bind(server.as_str())
        .bind(stamped(stamp))
        .bind(worked)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn keys_due(&self, now: Timestamp) -> Result<Vec<ServerId>, ServerStoreError> {
        let due: Vec<(String,)> =
            sqlx::query_as(concat!("SELECT c.id FROM server_connections c WHERE ", due!(), " ORDER BY c.id"))
                .bind(overdue(now))
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(readable(due, |(id,)| ServerId::parse(&id).map_err(|e| corrupt("server_connections", e))))
    }

    /// On one connection with what comes after, for a caller that lets only so many be out (decision 1288).
    async fn give_up_key(
        &self,
        server: &ServerId,
        now: Timestamp,
    ) -> Result<Option<ServerConnection>, ServerStoreError> {
        let given_up = self.pool.in_transaction(async |tx| forget_if_due(tx, server, now).await).await;
        given_up.map_err(unavailable)?
    }
}

/// What `give_up_key` does in `tx`. The rule is judged in a statement of its own once the lock is held, so it sees an
/// install that began while this waited: one statement would judge the installs as they were when it started. The lock is
/// held until the key is gone.
async fn forget_if_due(
    mut tx: Transaction<'_, Postgres>,
    server: &ServerId,
    now: Timestamp,
) -> Result<Option<ServerConnection>, ServerStoreError> {
    let held: Option<ConnectionRow> = sqlx::query_as(concat!(
        "SELECT ",
        connection_columns!(),
        " FROM server_connections WHERE id = $1 FOR UPDATE"
    ))
    .bind(server.as_str())
    .fetch_optional(&mut *tx)
    .await
    .map_err(unavailable)?;
    let Some(held) = held.map(connection).transpose()? else {
        tx.rollback().await.map_err(unavailable)?;
        return Ok(None);
    };
    let due: bool = sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM server_connections c WHERE c.id = $2 AND ",
        due!(),
        ")"
    ))
    .bind(overdue(now))
    .bind(server.as_str())
    .fetch_one(&mut *tx)
    .await
    .map_err(unavailable)?;
    if !due {
        tx.rollback().await.map_err(unavailable)?;
        return Ok(None);
    }
    sqlx::query(
        "UPDATE server_connections SET public_key = NULL, sealed_key = NULL WHERE id = $1 AND team = $2",
    )
    .bind(server.as_str())
    .bind(held.team.as_str())
    .execute(&mut *tx)
    .await
    .map_err(unavailable)?;
    tx.commit().await.map_err(unavailable)?;
    Ok(Some(held))
}

#[cfg(test)]
#[path = "ssh_installs_tests.rs"]
mod tests;
