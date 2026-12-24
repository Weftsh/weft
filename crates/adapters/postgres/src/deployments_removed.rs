//! Removing a branch's deployments (decision 0258; `Remove` in `specs/tla/PreviewRemoval.tla`).

use std::collections::BTreeSet;

use weft_domain::{ProductionAlias, ProjectId, Removed, RevisionId};
use weft_ports::DeploymentStoreError;

use crate::deployments_row::unavailable;
use crate::{PgStores, corrupt, millis};

/// Marks the branch's deployments up to one (`$3`, none for all), newest first. They are locked in the order they were
/// made, so two removals at once take turns, and the second finds none left.
const MARK: &str = "WITH marked AS (UPDATE revisions SET removed_at = $4, removed_by = $5 WHERE id IN \
     (SELECT id FROM revisions WHERE project = $1 AND branch = $2 AND seq <= COALESCE($3, seq) \
     AND promoted_from IS NULL AND removed_at IS NULL ORDER BY seq FOR UPDATE) RETURNING id, seq) \
     SELECT id FROM marked ORDER BY seq DESC";

/// Moves the alias's version on. A project that has none yet gets the empty one it reads as.
const MOVE_ON: &str = "INSERT INTO aliases (project, previous, keep, version) VALUES ($1, '{}', $2, 1) \
     ON CONFLICT (project) DO UPDATE SET version = aliases.version + 1";

impl PgStores {
    /// Which of `named`, each of one of `projects`, were removed.
    pub(crate) async fn removed_among(
        &self,
        projects: &[ProjectId],
        named: &BTreeSet<RevisionId>,
    ) -> Result<BTreeSet<RevisionId>, DeploymentStoreError> {
        let projects: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let ids: Vec<&str> = named.iter().map(RevisionId::as_str).collect();
        let removed: BTreeSet<String> = sqlx::query_scalar(
            "SELECT id FROM revisions WHERE id = ANY($1) AND project = ANY($2) AND removed_at IS NOT NULL",
        )
        .bind(ids)
        .bind(projects)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?
        .into_iter()
        .collect();
        Ok(named.iter().filter(|id| removed.contains(id.as_str())).cloned().collect())
    }

    /// One transaction. The deployments are written before the alias, as a project's deletion does, so neither waits for
    /// the other in a circle.
    pub(crate) async fn mark_removed(
        &self,
        project: &ProjectId,
        branch: &str,
        newest: Option<&RevisionId>,
        removed: &Removed,
    ) -> Result<Vec<RevisionId>, DeploymentStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let mut up_to: Option<i64> = None;
        if let Some(newest) = newest {
            let found = sqlx::query_scalar(
                "SELECT seq FROM revisions WHERE id = $1 AND project = $2 AND branch = $3",
            )
            .bind(newest.as_str())
            .bind(project.as_str())
            .bind(branch)
            .fetch_optional(&mut *tx)
            .await
            .map_err(unavailable)?;
            up_to = Some(found.ok_or_else(|| DeploymentStoreError::UnknownRevision(newest.clone()))?);
        }
        let marked: Vec<String> = sqlx::query_scalar(MARK)
            .bind(project.as_str())
            .bind(branch)
            .bind(up_to)
            .bind(millis(removed.at))
            .bind(&removed.by)
            .fetch_all(&mut *tx)
            .await
            .map_err(unavailable)?;
        // Whoever marked them before moved the version on with them.
        if marked.is_empty() {
            return Ok(Vec::new());
        }
        // One branch's own, told whole or not at all: what is not told would never be cleaned up.
        // ast-grep-ignore: list-read-fails-whole
        let ids = marked.iter().map(|id| RevisionId::parse(id)).collect::<Result<Vec<_>, _>>();
        let ids = ids.map_err(|e| unavailable(corrupt("revisions", e)))?;
        sqlx::query(MOVE_ON)
            .bind(project.as_str())
            .bind(i32::try_from(ProductionAlias::default().keep()).unwrap_or(i32::MAX))
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(ids)
    }
}
