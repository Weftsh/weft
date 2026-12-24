use std::collections::{BTreeSet, HashMap};

use weft_domain::{
    ProductionAlias, ProjectId, Removed, Revision, RevisionId, RevisionStatus, Running, SmokeTest,
    without_nul,
};
use weft_ports::{DeploymentStore, DeploymentStoreError, Routed, Standing};

use crate::deployments_row::{Row, github_json, json, revision, smoke_json, status_text, stood, unavailable};
use crate::{PgStores, corrupt, millis, readable};

/// The columns a revision is read from, as a macro so every query stays a literal `concat!` builds.
macro_rules! columns {
    () => {
        "id, project, branch, commit_sha, status, failure, warnings, created_at, environment, running, smoke, github, \
         commit_message, promoted_from, removed_at, removed_by"
    };
}
pub(crate) use columns as revision_columns;

/// The same columns, of `revisions` joined as `r`.
macro_rules! joined_columns {
    () => {
        "r.id, r.project, r.branch, r.commit_sha, r.status, r.failure, r.warnings, r.created_at, r.environment, r.running, \
         r.smoke, r.github, r.commit_message, r.promoted_from, r.removed_at, r.removed_by"
    };
}
pub(crate) use joined_columns as joined_revision_columns;

/// The newest deployment of each branch of the projects `$of` names that the branch's name may reach
/// (`Revision::answers_for_its_branch`), read from the index `revisions_routed_by_branch`.
macro_rules! newest_routed {
    ($of:expr) => {
        concat!(
            "(SELECT DISTINCT ON (project, branch) * FROM revisions WHERE ",
            $of,
            " AND status = 'ready' AND promoted_from IS NULL AND removed_at IS NULL",
            " ORDER BY project, branch, seq DESC) newest"
        )
    };
}
pub(crate) use newest_routed;

macro_rules! routed {
    () => {
        concat!("SELECT ", columns!(), " FROM ", newest_routed!("project = ANY($1)"), " ORDER BY seq DESC")
    };
}

/// An alias as its row holds it: current, previous (oldest first), keep, version, whether it was rolled back, and the
/// builds passed over.
pub(crate) type AliasRow = (Option<String>, Vec<String>, i32, i64, bool, Vec<String>);

macro_rules! alias_columns {
    () => {
        "current, previous, keep, version, rolled_back, passed_over"
    };
}
pub(crate) use alias_columns;

/// One project's own alias, written back as it is read: whole, or not at all.
pub(crate) fn alias(
    (current, previous, keep, version, rolled_back, passed_over): AliasRow,
) -> Result<ProductionAlias, DeploymentStoreError> {
    let parse = |id: &str| RevisionId::parse(id).map_err(|e| unavailable(corrupt("aliases", e)));
    // ast-grep-ignore: list-read-fails-whole
    let all = |ids: &[String]| ids.iter().map(|id| parse(id)).collect::<Result<Vec<_>, _>>();
    let alias = ProductionAlias::from_parts(
        current.as_deref().map(parse).transpose()?,
        all(&previous)?,
        usize::try_from(keep).unwrap_or(0),
        u64::try_from(version).unwrap_or(0),
        rolled_back,
    );
    Ok(alias.passing_over(all(&passed_over)?))
}

/// Writes a new revision, alone or in the transaction `to` belongs to.
pub(crate) async fn add(to: impl sqlx::PgExecutor<'_>, r: Revision) -> Result<(), DeploymentStoreError> {
    sqlx::query(concat!(
        "INSERT INTO revisions (",
        columns!(),
        ") VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)"
    ))
    .bind(r.id.as_str())
    .bind(r.project.as_str())
    .bind(&r.branch)
    .bind(&r.commit)
    .bind(status_text(r.status))
    .bind(&r.failure)
    .bind(&r.warnings)
    .bind(millis(r.created_at))
    .bind(r.environment.as_str())
    .bind(r.running.as_ref().map(json).transpose()?)
    .bind(r.smoke.as_ref().map(smoke_json).transpose()?)
    .bind(r.github.as_ref().map(github_json).transpose()?)
    .bind(r.commit_message.map(without_nul))
    .bind(r.promoted_from.as_ref().map(RevisionId::as_str))
    .bind(r.removed.as_ref().map(|removed| millis(removed.at)))
    .bind(r.removed.map(|removed| removed.by))
    .execute(to)
    .await
    .map_err(unavailable)?;
    Ok(())
}

impl DeploymentStore for PgStores {
    async fn add_revision(&self, r: Revision) -> Result<(), DeploymentStoreError> {
        add(&self.pool, r).await
    }

    #[allow(clippy::too_many_arguments)] // mirrors DeploymentStore::set_status
    async fn set_status(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        status: RevisionStatus,
        failure: Option<String>,
        warnings: Vec<String>,
        commit: Option<String>,
        commit_message: Option<String>,
    ) -> Result<(), DeploymentStoreError> {
        let done = sqlx::query(
            "UPDATE revisions SET status = $3, failure = $4, warnings = $5, \
             commit_sha = COALESCE(commit_sha, $6), commit_message = COALESCE(commit_message, $7) \
             WHERE project = $1 AND id = $2",
        )
        .bind(project.as_str())
        .bind(revision.as_str())
        .bind(status_text(status))
        .bind(failure.map(without_nul))
        .bind(warnings.into_iter().map(without_nul).collect::<Vec<_>>())
        .bind(commit)
        .bind(commit_message.map(without_nul))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        if done.rows_affected() == 0 {
            return Err(DeploymentStoreError::UnknownRevision(revision.clone()));
        }
        Ok(())
    }

    async fn set_running(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        running: Running,
    ) -> Result<(), DeploymentStoreError> {
        let done = sqlx::query("UPDATE revisions SET running = $3 WHERE project = $1 AND id = $2")
            .bind(project.as_str())
            .bind(revision.as_str())
            .bind(json(&running)?)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        if done.rows_affected() == 0 {
            return Err(DeploymentStoreError::UnknownRevision(revision.clone()));
        }
        Ok(())
    }

    async fn set_smoke(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        smoke: SmokeTest,
    ) -> Result<(), DeploymentStoreError> {
        let done = sqlx::query("UPDATE revisions SET smoke = $3 WHERE project = $1 AND id = $2")
            .bind(project.as_str())
            .bind(revision.as_str())
            .bind(smoke_json(&smoke)?)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        if done.rows_affected() == 0 {
            return Err(DeploymentStoreError::UnknownRevision(revision.clone()));
        }
        Ok(())
    }

    async fn revision(
        &self,
        project: &ProjectId,
        id: &RevisionId,
    ) -> Result<Option<Revision>, DeploymentStoreError> {
        let row: Option<Row> =
            sqlx::query_as(concat!("SELECT ", columns!(), " FROM revisions WHERE project = $1 AND id = $2"))
                .bind(project.as_str())
                .bind(id.as_str())
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        row.map(revision).transpose()
    }

    async fn revisions(&self, project: &ProjectId) -> Result<Vec<Revision>, DeploymentStoreError> {
        let rows: Vec<Row> = sqlx::query_as(concat!(
            "SELECT ",
            columns!(),
            " FROM revisions WHERE project = $1 ORDER BY seq DESC"
        ))
        .bind(project.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, revision))
    }

    /// One read of the ids alone, however many revisions the project has.
    async fn known(
        &self,
        project: &ProjectId,
        named: &BTreeSet<RevisionId>,
    ) -> Result<BTreeSet<RevisionId>, DeploymentStoreError> {
        let ids: Vec<&str> = named.iter().map(RevisionId::as_str).collect();
        let known: Vec<String> =
            sqlx::query_scalar("SELECT id FROM revisions WHERE project = $1 AND id = ANY($2)")
                .bind(project.as_str())
                .bind(ids)
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(named.iter().filter(|id| known.iter().any(|known| known == id.as_str())).cloned().collect())
    }

    async fn building(
        &self,
        projects: &[ProjectId],
        named: &BTreeSet<RevisionId>,
    ) -> Result<BTreeSet<RevisionId>, DeploymentStoreError> {
        let projects: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let ids: Vec<&str> = named.iter().map(RevisionId::as_str).collect();
        let building: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM revisions WHERE id = ANY($1) AND project = ANY($2) AND status = 'building'",
        )
        .bind(ids)
        .bind(projects)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(named.iter().filter(|id| building.iter().any(|found| found == id.as_str())).cloned().collect())
    }

    async fn removed(
        &self,
        projects: &[ProjectId],
        named: &BTreeSet<RevisionId>,
    ) -> Result<BTreeSet<RevisionId>, DeploymentStoreError> {
        self.removed_among(projects, named).await
    }

    async fn alias(&self, project: &ProjectId) -> Result<ProductionAlias, DeploymentStoreError> {
        let row: Option<AliasRow> =
            sqlx::query_as(concat!("SELECT ", alias_columns!(), " FROM aliases WHERE project = $1"))
                .bind(project.as_str())
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        row.map(alias).transpose().map(Option::unwrap_or_default)
    }

    /// The compare-and-set: written only if the stored version is still `read_at` (no row counts as 0).
    async fn save_alias(
        &self,
        project: &ProjectId,
        alias: &ProductionAlias,
        read_at: u64,
    ) -> Result<(), DeploymentStoreError> {
        let read = i64::try_from(read_at).map_err(unavailable)?;
        let sql = if read == 0 {
            "INSERT INTO aliases (project, current, previous, keep, version, rolled_back, passed_over) \
             VALUES ($1, $2, $3, $4, $5, $7, $8) \
             ON CONFLICT (project) DO UPDATE SET current = EXCLUDED.current, previous = EXCLUDED.previous, \
             keep = EXCLUDED.keep, version = EXCLUDED.version, rolled_back = EXCLUDED.rolled_back, \
             passed_over = EXCLUDED.passed_over WHERE aliases.version = $6"
        } else {
            "UPDATE aliases SET current = $2, previous = $3, keep = $4, version = $5, rolled_back = $7, \
             passed_over = $8 WHERE project = $1 AND version = $6"
        };
        let ids = |ids: &[RevisionId]| ids.iter().map(ToString::to_string).collect::<Vec<_>>();
        let done = sqlx::query(sql)
            .bind(project.as_str())
            .bind(alias.current().map(RevisionId::as_str))
            .bind(ids(alias.previous()))
            .bind(i32::try_from(alias.keep()).unwrap_or(i32::MAX))
            .bind(i64::try_from(alias.version()).map_err(unavailable)?)
            .bind(read)
            .bind(alias.rolled_back())
            .bind(ids(alias.passed_over()))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        if done.rows_affected() == 0 {
            return Err(DeploymentStoreError::Conflict);
        }
        Ok(())
    }

    async fn remove_branch(
        &self,
        project: &ProjectId,
        branch: &str,
        newest: Option<&RevisionId>,
        removed: Removed,
    ) -> Result<Vec<RevisionId>, DeploymentStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let marked = Self::mark_removed(&mut tx, project, branch, newest, &removed).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(marked)
    }

    /// Two reads whatever the number of projects: each one's newest revision, and the revision its alias serves.
    async fn standing(&self, projects: &[ProjectId]) -> Result<Vec<Standing>, DeploymentStoreError> {
        let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let newest: Vec<Row> = sqlx::query_as(concat!(
            "SELECT DISTINCT ON (project) ",
            columns!(),
            " FROM revisions WHERE project = ANY($1) ORDER BY project, seq DESC"
        ))
        .bind(&ids)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        let production: Vec<Row> = sqlx::query_as(concat!(
            "SELECT ",
            joined_columns!(),
            " FROM aliases a JOIN revisions r ON r.project = a.project AND r.id = a.current",
            " WHERE a.project = ANY($1)"
        ))
        .bind(&ids)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(stood(projects, newest, production))
    }

    /// Two reads whatever the number of projects: the newest deployment of each of their branches (`routed!`), and what
    /// each one's alias serves.
    async fn routed(&self, projects: &[ProjectId]) -> Result<Vec<Routed>, DeploymentStoreError> {
        let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let ready: Vec<Row> =
            sqlx::query_as(routed!()).bind(&ids).fetch_all(&self.pool).await.map_err(unavailable)?;
        let serving: Vec<(String, String)> = sqlx::query_as(
            "SELECT project, current FROM aliases WHERE project = ANY($1) AND current IS NOT NULL",
        )
        .bind(&ids)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        let production: HashMap<String, RevisionId> = readable(serving, |(project, current)| {
            RevisionId::parse(&current).map(|current| (project, current)).map_err(|e| corrupt("aliases", e))
        })
        .into_iter()
        .collect();
        let mut by_project: HashMap<ProjectId, Vec<Revision>> = HashMap::new();
        for revision in readable(ready, revision) {
            by_project.entry(revision.project.clone()).or_default().push(revision);
        }
        Ok(projects
            .iter()
            .map(|project| Routed {
                project: project.clone(),
                production: production.get(project.as_str()).cloned(),
                ready: by_project.remove(project).unwrap_or_default(),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::{fresh, run};

    #[test]
    fn reads_what_is_routed_from_an_index_that_holds_nothing_removed() {
        run(async {
            let (stores, ()) = fresh().await;
            // 200 projects of 100 deployments each, all but the newest of each removed.
            for statement in [
                "INSERT INTO revisions (id, project, branch, status, created_at, environment, removed_at, removed_by) \
                 SELECT 'rev_' || p || '_' || n, 'prj_' || p, 'b' || n, 'ready', 1, 'preview', \
                 CASE WHEN n < 100 THEN 1 END, CASE WHEN n < 100 THEN 'ada' END \
                 FROM generate_series(1, 200) p, generate_series(1, 100) n",
                "ANALYZE revisions",
            ] {
                sqlx::query(statement).execute(&stores.pool).await.unwrap();
            }
            let plan: Vec<String> = sqlx::query_scalar(concat!("EXPLAIN (ANALYZE, BUFFERS) ", routed!()))
                .bind(vec!["prj_1", "prj_2"])
                .fetch_all(&stores.pool)
                .await
                .unwrap();
            assert!(plan.iter().any(|line| line.contains("revisions_routed_by_branch")), "{plan:#?}");
            assert!(!plan.iter().any(|line| line.contains("Rows Removed by Filter")), "{plan:#?}");
        });
    }
}
