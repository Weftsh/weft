use weft_domain::{BypassToken, ProjectId, TokenScope};
use weft_ports::{BypassStore, BypassStoreError};

use crate::{PgStores, corrupt, millis, readable, timestamp};

/// What is kept of a token: its digest, and never the token itself.
macro_rules! bypass_columns {
    () => {
        "project, id, digest, scope, created_at"
    };
}
pub(crate) use bypass_columns;

pub(crate) type Row = (String, String, String, String, i64);

fn unavailable(error: impl std::fmt::Display) -> BypassStoreError {
    BypassStoreError::Unavailable(error.to_string())
}

pub(crate) fn read(
    (project, id, digest, scope, created_at): Row,
) -> Result<(ProjectId, BypassToken), BypassStoreError> {
    let bad = |what: &dyn std::fmt::Display| unavailable(corrupt("bypass_tokens", what));
    let scope = TokenScope::parse(&scope).ok_or_else(|| bad(&format!("scope `{scope}`")))?;
    let project = ProjectId::parse(&project).map_err(|e| bad(&e))?;
    Ok((project, BypassToken { id, digest, scope, created_at: timestamp(created_at) }))
}

impl BypassStore for PgStores {
    /// Counts and writes in one transaction, under an advisory lock on the project's tokens.
    async fn add(
        &self,
        project: &ProjectId,
        token: BypassToken,
        most: usize,
    ) -> Result<(), BypassStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('bypass_tokens:' || $1, 0))")
            .bind(project.as_str())
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM bypass_tokens WHERE project = $1")
            .bind(project.as_str())
            .fetch_one(&mut *tx)
            .await
            .map_err(unavailable)?;
        let kept = usize::try_from(kept).unwrap_or(usize::MAX);
        if kept >= most {
            tx.rollback().await.map_err(unavailable)?;
            return Err(BypassStoreError::Full(kept));
        }
        sqlx::query(
            "INSERT INTO bypass_tokens (id, project, digest, scope, created_at) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(&token.id)
        .bind(project.as_str())
        .bind(&token.digest)
        .bind(token.scope.as_str())
        .bind(millis(token.created_at))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)
    }

    async fn revoke(&self, project: &ProjectId, id: &str) -> Result<bool, BypassStoreError> {
        let done = sqlx::query("DELETE FROM bypass_tokens WHERE project = $1 AND id = $2")
            .bind(project.as_str())
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(done.rows_affected() > 0)
    }

    async fn list(&self, project: &ProjectId) -> Result<Vec<BypassToken>, BypassStoreError> {
        let rows: Vec<Row> = sqlx::query_as(concat!(
            "SELECT ",
            bypass_columns!(),
            " FROM bypass_tokens WHERE project = $1 ORDER BY created_at, id"
        ))
        .bind(project.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, read).into_iter().map(|(_, token)| token).collect())
    }

    async fn all(&self) -> Result<Vec<(ProjectId, BypassToken)>, BypassStoreError> {
        let rows: Vec<Row> = sqlx::query_as(concat!(
            "SELECT ",
            bypass_columns!(),
            " FROM bypass_tokens ORDER BY project, created_at, id"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, read))
    }

    async fn of_projects(
        &self,
        projects: &[ProjectId],
    ) -> Result<Vec<(ProjectId, BypassToken)>, BypassStoreError> {
        let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let rows: Vec<Row> = sqlx::query_as(concat!(
            "SELECT ",
            bypass_columns!(),
            " FROM bypass_tokens WHERE project = ANY($1) ORDER BY project, created_at, id"
        ))
        .bind(&ids)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, read))
    }
}
