//! How far each server's install keys have gone (decision 0180), in `install_keys`: each a single statement, so no
//! other call comes between its read and its write.

use weft_domain::{ServerId, TeamId};
use weft_ports::{InstallAdmission, InstallKeyStore, ServerStoreError};

use crate::PgStores;
use crate::servers::unavailable;

impl InstallKeyStore for PgStores {
    async fn admit(
        &self,
        server: &ServerId,
        team: &TeamId,
        stamp: u64,
    ) -> Result<InstallAdmission, ServerStoreError> {
        // Stamps are a clock's milliseconds: one past what a column holds was never signed.
        let Ok(stamp) = i64::try_from(stamp) else { return Ok(InstallAdmission::Spent) };
        let (retired, accepted): (bool, bool) = sqlx::query_as(
            "WITH gone AS (SELECT 1 FROM servers WHERE id = $1 AND standing = 'retired'), \
             admitted AS ( \
               INSERT INTO install_keys (server, team, used) SELECT $1, $2, $3 WHERE NOT EXISTS (SELECT 1 FROM gone) \
               ON CONFLICT (server, team) DO UPDATE SET used = GREATEST(install_keys.used, excluded.used) \
               WHERE install_keys.sealed < excluded.used \
               RETURNING 1) \
             SELECT EXISTS (SELECT 1 FROM gone), EXISTS (SELECT 1 FROM admitted)",
        )
        .bind(server.as_str())
        .bind(team.as_str())
        .bind(stamp)
        .fetch_one(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(match (retired, accepted) {
            (true, _) => InstallAdmission::Retired,
            (false, true) => InstallAdmission::Accepted,
            (false, false) => InstallAdmission::Spent,
        })
    }

    async fn own_key_used(&self, server: &ServerId, team: &TeamId) -> Result<bool, ServerStoreError> {
        // A statement in WITH that changes rows runs to its end whether or not the query reads it.
        sqlx::query_scalar(
            "WITH sealed AS ( \
               UPDATE install_keys SET sealed = used WHERE server = $1 AND team = $2 AND sealed < used RETURNING 1) \
             SELECT EXISTS (SELECT 1 FROM servers WHERE id = $1 AND standing = 'retired')",
        )
        .bind(server.as_str())
        .bind(team.as_str())
        .fetch_one(&self.pool)
        .await
        .map_err(unavailable)
    }
}
