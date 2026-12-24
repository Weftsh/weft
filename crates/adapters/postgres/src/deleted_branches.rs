//! The removals that wait for deleted branches on Postgres (decision 0258; `specs/tla/PreviewRemoval.tla`).
//!
//! What reads the branch's newest deployment or its waiting removal and then writes holds the project's row first
//! ([`alone`]). Without it a push's deployment and a deletion written at once would not see each other: the removal would
//! wait for the older deployment, and the newest never go ("called-off-once"). The project's deletion locks that row
//! first too, so neither waits for the other in a circle.

use std::collections::BTreeMap;

use weft_domain::{ProjectId, Removed, Revision, RevisionId, Timestamp, WaitingRemoval};
use weft_ports::{DeletedBranches, DeploymentStoreError};

use crate::deployments_row::unavailable;
use crate::{PgStores, corrupt, millis, readable, timestamp};

/// A waiting removal as it is read: its branch, the newest deployment it takes, and when it is due.
macro_rules! waiting_columns {
    () => {
        "branch, newest, due_at"
    };
}
pub(crate) use waiting_columns;

pub(crate) type WaitingRow = (String, String, i64);

/// By their branches. One that does not read back is left out, and said.
pub(crate) fn waiting(rows: Vec<WaitingRow>) -> BTreeMap<String, WaitingRemoval> {
    let read = readable(rows, |(branch, newest, due)| {
        let newest = RevisionId::parse(&newest).map_err(|e| corrupt("preview_removals", e));
        newest.map(|newest| (branch, WaitingRemoval { newest, due: timestamp(due) }))
    });
    read.into_iter().collect()
}

const CALL_OFF: &str = "DELETE FROM preview_removals WHERE project = $1 AND branch = $2";

/// Holds `project`'s row until `tx` ends, beside everyone else who does, and says its production branch: none once the
/// project is deleted.
async fn alone(
    tx: &mut sqlx::PgConnection,
    project: &ProjectId,
) -> Result<Option<String>, DeploymentStoreError> {
    sqlx::query_scalar("SELECT production_branch FROM projects WHERE id = $1 FOR NO KEY UPDATE")
        .bind(project.as_str())
        .fetch_optional(tx)
        .await
        .map_err(unavailable)
}

impl DeletedBranches for PgStores {
    async fn branch_deleted(
        &self,
        project: &ProjectId,
        branch: &str,
        due: Timestamp,
    ) -> Result<(), DeploymentStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        alone(&mut tx, project).await?;
        sqlx::query(
            "INSERT INTO preview_removals (project, branch, newest, due_at) \
             SELECT project, branch, id, $3 FROM revisions WHERE project = $1 AND branch = $2 \
             AND promoted_from IS NULL AND removed_at IS NULL ORDER BY seq DESC LIMIT 1 \
             ON CONFLICT (project, branch) DO NOTHING",
        )
        .bind(project.as_str())
        .bind(branch)
        .bind(millis(due))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)
    }

    async fn branch_pushed(&self, project: &ProjectId, branch: &str) -> Result<(), DeploymentStoreError> {
        let called_off = sqlx::query(CALL_OFF).bind(project.as_str()).bind(branch).execute(&self.pool).await;
        called_off.map(|_| ()).map_err(unavailable)
    }

    async fn waiting_removals(
        &self,
        project: &ProjectId,
    ) -> Result<BTreeMap<String, WaitingRemoval>, DeploymentStoreError> {
        const OF: &str = concat!("SELECT ", waiting_columns!(), " FROM preview_removals WHERE project = $1");
        let rows: Vec<WaitingRow> =
            sqlx::query_as(OF).bind(project.as_str()).fetch_all(&self.pool).await.map_err(unavailable)?;
        Ok(waiting(rows))
    }

    async fn add_pushed(&self, revision: Revision) -> Result<(), DeploymentStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        alone(&mut tx, &revision.project).await?;
        sqlx::query(CALL_OFF)
            .bind(revision.project.as_str())
            .bind(&revision.branch)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        crate::deployments::add(&mut *tx, revision).await?;
        tx.commit().await.map_err(unavailable)
    }

    async fn add_unless_waiting(&self, revision: Revision) -> Result<bool, DeploymentStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        alone(&mut tx, &revision.project).await?;
        let waits: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM preview_removals WHERE project = $1 AND branch = $2)",
        )
        .bind(revision.project.as_str())
        .bind(&revision.branch)
        .fetch_one(&mut *tx)
        .await
        .map_err(unavailable)?;
        if waits {
            return Ok(false);
        }
        crate::deployments::add(&mut *tx, revision).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(true)
    }

    async fn due_removals(&self, now: Timestamp) -> Result<Vec<(ProjectId, String)>, DeploymentStoreError> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT project, branch FROM preview_removals WHERE due_at <= $1 ORDER BY due_at, project, branch",
        )
        .bind(millis(now))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, |(project, branch)| {
            ProjectId::parse(&project).map(|id| (id, branch)).map_err(|e| corrupt("preview_removals", e))
        }))
    }

    /// The transaction reads the production branch too: one that became it a moment ago waits for the next look, which
    /// drops it.
    async fn remove_due(
        &self,
        project: &ProjectId,
        branch: &str,
        removed: Removed,
    ) -> Result<Vec<RevisionId>, DeploymentStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        if alone(&mut tx, project).await?.as_deref() == Some(branch) {
            return Ok(Vec::new());
        }
        let newest: Option<String> = sqlx::query_scalar(
            "DELETE FROM preview_removals WHERE project = $1 AND branch = $2 AND due_at <= $3 RETURNING newest",
        )
        .bind(project.as_str())
        .bind(branch)
        .bind(millis(removed.at))
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?;
        let Some(newest) = newest else { return Ok(Vec::new()) };
        let newest = RevisionId::parse(&newest).map_err(|e| unavailable(corrupt("preview_removals", e)))?;
        let marked = Self::mark_removed(&mut tx, project, branch, Some(&newest), &removed).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(marked)
    }
}
