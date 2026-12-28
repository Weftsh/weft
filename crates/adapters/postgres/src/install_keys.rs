//! How far each server's install keys have gone (decision 0180) and the call key bound to it (decision 0181), in
//! `install_keys`: each change a single statement, so no other call comes between its read and its write.

use weft_domain::{ServerId, TeamId, Timestamp};
use weft_ports::{InstallAdmission, InstallKeyStore, OwnAdmission, ServerStoreError};

use crate::servers::unavailable;
use crate::{PgStores, millis};

/// Checks a call's own key and has the install keys before it sealed, for `own_key_used`.
pub(crate) const OWN_KEY: &str = "WITH sealed AS ( \
       UPDATE install_keys SET sealed = used \
       WHERE server = $1 AND team = $2 AND sealed < used AND call_key IS NOT DISTINCT FROM $3 RETURNING 1), \
     there AS ( \
       UPDATE servers SET last_seen = $4 \
       WHERE id = $1 AND team = $2 AND standing <> 'retired' AND last_seen < $4 \
       AND (SELECT call_key FROM install_keys WHERE server = $1 AND team = $2) IS NOT DISTINCT FROM $3) \
     SELECT EXISTS (SELECT 1 FROM servers WHERE id = $1 AND standing = 'retired'), \
       (SELECT call_key FROM install_keys WHERE server = $1 AND team = $2)";

impl InstallKeyStore for PgStores {
    async fn admit(
        &self,
        server: &ServerId,
        team: &TeamId,
        stamp: u64,
        key: &str,
        there: Option<Timestamp>,
    ) -> Result<InstallAdmission, ServerStoreError> {
        // Stamps are a clock's milliseconds: one past what a column holds was never signed.
        let Ok(stamp) = i64::try_from(stamp) else { return Ok(InstallAdmission::Spent) };
        // `Binding::admit_install`: a newer install than the one bound binds the key while no own key has been used
        // since it; the same install with the same key is answered again. A conflict's WHERE is judged on the row as
        // the statement that holds its lock left it, so of two keys presented at once for one install, one binds.
        let (retired, accepted): (bool, bool) = sqlx::query_as(
            "WITH gone AS (SELECT 1 FROM servers WHERE id = $1 AND standing = 'retired'), \
             admitted AS ( \
               INSERT INTO install_keys AS k (server, team, used, call_key, call_key_for) \
               SELECT $1, $2, $3, $4, $3 WHERE NOT EXISTS (SELECT 1 FROM gone) AND $3 > 0 \
               ON CONFLICT (server, team) DO UPDATE \
               SET used = GREATEST(k.used, excluded.used), call_key = excluded.call_key, call_key_for = excluded.used \
               WHERE (k.call_key_for < excluded.used AND k.sealed < excluded.used) \
                  OR (k.call_key_for = excluded.used AND k.call_key = excluded.call_key) \
               RETURNING 1), \
             there AS ( \
               UPDATE servers SET last_seen = $5 WHERE id = $1 AND team = $2 AND standing <> 'retired' \
               AND last_seen < $5 AND EXISTS (SELECT 1 FROM admitted)) \
             SELECT EXISTS (SELECT 1 FROM gone), EXISTS (SELECT 1 FROM admitted)",
        )
        .bind(server.as_str())
        .bind(team.as_str())
        .bind(stamp)
        .bind(key)
        .bind(there.map(millis))
        .fetch_one(&self.pool)
        .await
        .map_err(unavailable)?;
        match (retired, accepted) {
            (true, _) => Ok(InstallAdmission::Retired),
            (false, true) => Ok(InstallAdmission::Accepted),
            (false, false) => self.refused_install(server, team, stamp, key).await,
        }
    }

    async fn own_key_used(
        &self,
        server: &ServerId,
        team: &TeamId,
        presented: Option<&str>,
        there: Option<Timestamp>,
    ) -> Result<OwnAdmission, ServerStoreError> {
        // `Binding::own_key`, admitted, seals every install key accepted so far. A statement in WITH that changes rows
        // runs to its end whether or not the query reads it; it seals, and takes the server for `there`, only where the
        // key bound is the one presented.
        let (retired, bound): (bool, Option<String>) = sqlx::query_as(OWN_KEY)
            .bind(server.as_str())
            .bind(team.as_str())
            .bind(presented)
            .bind(there.map(millis))
            .fetch_one(&self.pool)
            .await
            .map_err(unavailable)?;
        match (retired, bound.as_deref(), presented) {
            (true, ..) => Ok(OwnAdmission::Retired),
            (false, None, None) => Ok(OwnAdmission::Admitted),
            (false, None, Some(key)) => self.bind(server, team, key).await,
            (false, Some(bound), Some(key)) if bound == key => Ok(OwnAdmission::Admitted),
            (false, Some(_), None) => Ok(OwnAdmission::Unsigned),
            (false, Some(_), Some(_)) => Ok(OwnAdmission::OtherKey),
        }
    }
}

impl PgStores {
    /// Why an install key was refused: its install bound another key (taken), or anything else (spent). Read after
    /// the refusal, so only what it says, not whether it was refused, could be a moment old.
    async fn refused_install(
        &self,
        server: &ServerId,
        team: &TeamId,
        stamp: i64,
        key: &str,
    ) -> Result<InstallAdmission, ServerStoreError> {
        let taken: Option<bool> = sqlx::query_scalar(
            "SELECT call_key_for = $3 AND call_key IS DISTINCT FROM $4 FROM install_keys WHERE server = $1 AND team = $2",
        )
        .bind(server.as_str())
        .bind(team.as_str())
        .bind(stamp)
        .bind(key)
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(if taken == Some(true) { InstallAdmission::Taken } else { InstallAdmission::Spent })
    }

    /// Binds `key` to a server with none bound, for the newest install accepted, sealing every one accepted so far: a
    /// server installed before call keys, at its first signed call. Another call may bind first; the key bound then is
    /// read again in a statement of its own, which sees it, where the one before ran on what was there as it started.
    async fn bind(
        &self,
        server: &ServerId,
        team: &TeamId,
        key: &str,
    ) -> Result<OwnAdmission, ServerStoreError> {
        let bound: Option<String> = sqlx::query_scalar(
            "INSERT INTO install_keys AS k (server, team, used, call_key) VALUES ($1, $2, 0, $3) \
             ON CONFLICT (server, team) DO UPDATE SET call_key = excluded.call_key, call_key_for = k.used, sealed = k.used \
             WHERE k.call_key IS NULL \
             RETURNING call_key",
        )
        .bind(server.as_str())
        .bind(team.as_str())
        .bind(key)
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        if bound.is_some() {
            return Ok(OwnAdmission::Admitted);
        }
        let bound: Option<String> =
            sqlx::query_scalar("SELECT call_key FROM install_keys WHERE server = $1 AND team = $2")
                .bind(server.as_str())
                .bind(team.as_str())
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?
                .flatten();
        Ok(if bound.as_deref() == Some(key) { OwnAdmission::Admitted } else { OwnAdmission::OtherKey })
    }
}
