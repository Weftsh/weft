use weft_domain::{EnvName, EnvTarget, ProjectId, ServiceId};
use weft_ports::{EnvStore, EnvStoreError, NamedEnv, StoredEnv};

use crate::{PgStores, corrupt, millis, timestamp};

fn unavailable(error: impl std::fmt::Display) -> EnvStoreError {
    EnvStoreError::Unavailable(error.to_string())
}

/// A value as its row is read: its name, environment, sealed text, whether it is write-only, when it last changed and the
/// service that wrote it.
type Row = (String, String, Vec<u8>, bool, i64, Option<String>);

/// A project's variables, with their sealed values.
pub(crate) const OF_PROJECT: &str = "SELECT name, target, sealed, write_only, updated_at, service FROM env_vars WHERE project = $1 \
     ORDER BY name, CASE target WHEN 'production' THEN 0 ELSE 1 END";

impl EnvStore for PgStores {
    async fn set(&self, project: &ProjectId, value: StoredEnv) -> Result<(), EnvStoreError> {
        sqlx::query(
            "INSERT INTO env_vars (project, name, target, sealed, write_only, updated_at, service) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) \
             ON CONFLICT (project, name, target) DO UPDATE SET \
             sealed = EXCLUDED.sealed, write_only = EXCLUDED.write_only, updated_at = EXCLUDED.updated_at, \
             service = EXCLUDED.service",
        )
        .bind(project.as_str())
        .bind(value.name.as_str())
        .bind(value.target.as_str())
        .bind(&value.sealed)
        .bind(value.write_only)
        .bind(millis(value.updated_at))
        .bind(value.service.as_ref().map(ServiceId::as_str))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn unset(&self, project: &ProjectId, name: &EnvName) -> Result<bool, EnvStoreError> {
        let done = sqlx::query("DELETE FROM env_vars WHERE project = $1 AND name = $2")
            .bind(project.as_str())
            .bind(name.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(done.rows_affected() > 0)
    }

    async fn unset_target(
        &self,
        project: &ProjectId,
        name: &EnvName,
        target: EnvTarget,
    ) -> Result<bool, EnvStoreError> {
        let done = sqlx::query("DELETE FROM env_vars WHERE project = $1 AND name = $2 AND target = $3")
            .bind(project.as_str())
            .bind(name.as_str())
            .bind(target.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(done.rows_affected() > 0)
    }

    async fn list(&self, project: &ProjectId) -> Result<Vec<StoredEnv>, EnvStoreError> {
        let rows: Vec<Row> = sqlx::query_as(OF_PROJECT)
            .bind(project.as_str())
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        // All or none of a project's variables: an app deployed without the one that does not read may serve what it guards.
        // ast-grep-ignore: list-read-fails-whole
        rows.into_iter()
            .map(|(name, target, sealed, write_only, updated_at, service)| {
                let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("env_vars", e));
                Ok(StoredEnv {
                    name: EnvName::parse(&name).map_err(|e| bad(&e))?,
                    target: EnvTarget::parse(&target).map_err(|e| bad(&e))?,
                    sealed,
                    write_only,
                    service: service.map(|id| ServiceId::parse(&id)).transpose().map_err(|e| bad(&e))?,
                    updated_at: timestamp(updated_at),
                })
            })
            .collect()
    }

    async fn names(&self, project: &ProjectId) -> Result<Vec<NamedEnv>, EnvStoreError> {
        let rows: Vec<(String, String, bool, i64)> = sqlx::query_as(
            "SELECT name, target, write_only, updated_at FROM env_vars WHERE project = $1 \
             ORDER BY name, CASE target WHEN 'production' THEN 0 ELSE 1 END",
        )
        .bind(project.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        // All or none, as `list`: a list without the one that does not read would say that the app goes without it.
        // ast-grep-ignore: list-read-fails-whole
        rows.into_iter()
            .map(|(name, target, write_only, updated_at)| {
                let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("env_vars", e));
                Ok(NamedEnv {
                    name: EnvName::parse(&name).map_err(|e| bad(&e))?,
                    target: EnvTarget::parse(&target).map_err(|e| bad(&e))?,
                    write_only,
                    updated_at: timestamp(updated_at),
                })
            })
            .collect()
    }
}
