//! Removing a branch's deployments (decision 0258; `Remove` in `specs/tla/PreviewRemoval.tla`), and which of the many
//! that a server names are building, removed, gone, or their project's at all.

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

/// Those of the pairs `$1` and `$2` name that were removed, and that their project's production neither serves nor can go
/// back to. One statement sees one moment, so no removal or promote comes between the two reads.
const GONE: &str = "SELECT r.project, r.id FROM unnest($1::text[], $2::text[]) AS named (project, id) \
     JOIN revisions r ON r.project = named.project AND r.id = named.id \
     LEFT JOIN aliases a ON a.project = r.project \
     WHERE r.removed_at IS NOT NULL AND a.current IS DISTINCT FROM r.id AND r.id <> ALL (COALESCE(a.previous, '{}'))";

/// Those of the pairs `$1` and `$2` name that are a project and a deployment of it.
pub(crate) const KNOWN: &str = "SELECT r.project, r.id FROM unnest($1::text[], $2::text[]) AS named (project, id) \
     JOIN revisions r ON r.project = named.project AND r.id = named.id";

/// Those of the deployments `$1` of the projects `$2` that are still building.
pub(crate) const BUILDING: &str =
    "SELECT id FROM revisions WHERE id = ANY($1) AND project = ANY($2) AND status = 'building'";

/// Those of the deployments `$1` of the projects `$2` that were removed.
pub(crate) const REMOVED: &str =
    "SELECT id FROM revisions WHERE id = ANY($1) AND project = ANY($2) AND removed_at IS NOT NULL";

impl PgStores {
    /// Which of `named`, each of one of `projects`, are still building.
    pub(crate) async fn building_among(
        &self,
        projects: &[ProjectId],
        named: &BTreeSet<RevisionId>,
    ) -> Result<BTreeSet<RevisionId>, DeploymentStoreError> {
        let projects: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let ids: Vec<&str> = named.iter().map(RevisionId::as_str).collect();
        let building: Vec<String> = sqlx::query_scalar(BUILDING)
            .bind(ids)
            .bind(projects)
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(named.iter().filter(|id| building.iter().any(|found| found == id.as_str())).cloned().collect())
    }

    /// Which of `named`, each with its project, are gone.
    pub(crate) async fn gone_among(
        &self,
        named: &BTreeSet<(ProjectId, RevisionId)>,
    ) -> Result<BTreeSet<(ProjectId, RevisionId)>, DeploymentStoreError> {
        self.pairs_among(GONE, named).await
    }

    /// Which of `named`, each with its project, are that project's: one statement, or none where nothing is named.
    pub(crate) async fn known_among(
        &self,
        named: &BTreeSet<(ProjectId, RevisionId)>,
    ) -> Result<BTreeSet<(ProjectId, RevisionId)>, DeploymentStoreError> {
        if named.is_empty() {
            return Ok(BTreeSet::new());
        }
        self.pairs_among(KNOWN, named).await
    }

    /// Those of `named` that `asked` answers, which takes their projects and their ids as two lists.
    async fn pairs_among(
        &self,
        asked: &'static str,
        named: &BTreeSet<(ProjectId, RevisionId)>,
    ) -> Result<BTreeSet<(ProjectId, RevisionId)>, DeploymentStoreError> {
        let (projects, ids): (Vec<&str>, Vec<&str>) =
            named.iter().map(|(project, id)| (project.as_str(), id.as_str())).unzip();
        let rows: Vec<(String, String)> = sqlx::query_as(asked)
            .bind(projects)
            .bind(ids)
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        let found: BTreeSet<(&str, &str)> = rows.iter().map(|(of, id)| (of.as_str(), id.as_str())).collect();
        Ok(named.iter().filter(|(of, id)| found.contains(&(of.as_str(), id.as_str()))).cloned().collect())
    }

    /// Which of `named`, each of one of `projects`, were removed.
    pub(crate) async fn removed_among(
        &self,
        projects: &[ProjectId],
        named: &BTreeSet<RevisionId>,
    ) -> Result<BTreeSet<RevisionId>, DeploymentStoreError> {
        let projects: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let ids: Vec<&str> = named.iter().map(RevisionId::as_str).collect();
        let removed: BTreeSet<String> = sqlx::query_scalar(REMOVED)
            .bind(ids)
            .bind(projects)
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?
            .into_iter()
            .collect();
        Ok(named.iter().filter(|id| removed.contains(id.as_str())).cloned().collect())
    }

    /// In the transaction `tx`, which its caller commits. The deployments are written before the alias, as a project's
    /// deletion does, so neither waits for the other in a circle.
    pub(crate) async fn mark_removed(
        tx: &mut sqlx::PgConnection,
        project: &ProjectId,
        branch: &str,
        newest: Option<&RevisionId>,
        removed: &Removed,
    ) -> Result<Vec<RevisionId>, DeploymentStoreError> {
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
        Ok(ids)
    }
}
