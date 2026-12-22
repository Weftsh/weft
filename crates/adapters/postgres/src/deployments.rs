use std::collections::{BTreeSet, HashMap};

use weft_domain::{
    GitHubIds, ProductionAlias, ProjectId, Revision, RevisionId, RevisionStatus, Running, SmokeTest,
    without_nul,
};
use weft_ports::{DeploymentStore, DeploymentStoreError, Routed, Standing};

use crate::{PgStores, corrupt, millis, readable, timestamp};

type Row = (
    String,
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    Vec<String>,
    i64,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);
/// The columns a revision is read from, as a macro so every query stays a literal `concat!` builds.
macro_rules! columns {
    () => {
        "id, project, branch, commit_sha, status, failure, warnings, created_at, environment, running, smoke, github, \
         commit_message"
    };
}

/// The same columns, of `revisions` joined as `r`.
macro_rules! joined_columns {
    () => {
        "r.id, r.project, r.branch, r.commit_sha, r.status, r.failure, r.warnings, r.created_at, r.environment, r.running, \
         r.smoke, r.github, r.commit_message"
    };
}

pub(crate) fn unavailable(error: impl std::fmt::Display) -> DeploymentStoreError {
    DeploymentStoreError::Unavailable(error.to_string())
}

/// What a revision runs, as its column keeps it: JSON, in the domain's own shape.
fn json(running: &Running) -> Result<String, DeploymentStoreError> {
    serde_json::to_string(running).map_err(unavailable)
}

/// How a revision's smoke test went, as its column keeps it: JSON, in the domain's own shape.
fn smoke_json(smoke: &SmokeTest) -> Result<String, DeploymentStoreError> {
    serde_json::to_string(smoke).map_err(unavailable)
}

/// What GitHub said of a revision, as its column keeps it: JSON, in the domain's own shape (decision 0142).
fn github_json(github: &GitHubIds) -> Result<String, DeploymentStoreError> {
    serde_json::to_string(github).map_err(unavailable)
}

fn status_text(status: RevisionStatus) -> &'static str {
    match status {
        RevisionStatus::Building => "building",
        RevisionStatus::Ready => "ready",
        RevisionStatus::Failed => "failed",
        RevisionStatus::Skipped => "skipped",
    }
}

/// What a revision says of itself, or nothing where this release cannot read it. Nothing that serves the revision rests
/// on these, and leaving the revision out would take its app down.
fn facts<T>(id: &str, read: Option<Result<T, serde_json::Error>>) -> Option<T> {
    read?
        .inspect_err(
            |error| tracing::error!(revision = %id, %error, "what a revision says of itself does not read"),
        )
        .ok()
}

fn revision(
    (
        id,
        project,
        branch,
        commit,
        status,
        failure,
        warnings,
        created_at,
        environment,
        running,
        smoke,
        github,
        commit_message,
    ): Row,
) -> Result<Revision, DeploymentStoreError> {
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("revisions", e));
    Ok(Revision {
        id: RevisionId::parse(&id).map_err(|e| bad(&e))?,
        project: ProjectId::parse(&project).map_err(|e| bad(&e))?,
        environment: crate::environment(environment.as_deref(), &branch).map_err(|e| bad(&e))?,
        branch,
        commit,
        commit_message,
        status: match status.as_str() {
            "building" => RevisionStatus::Building,
            "ready" => RevisionStatus::Ready,
            "failed" => RevisionStatus::Failed,
            "skipped" => RevisionStatus::Skipped,
            other => return Err(bad(&format!("status `{other}`"))),
        },
        failure,
        warnings,
        running: facts(&id, running.map(|json| serde_json::from_str(&json))),
        smoke: facts(&id, smoke.map(|json| serde_json::from_str(&json))),
        github: facts(&id, github.map(|json| serde_json::from_str(&json))),
        created_at: timestamp(created_at),
    })
}

/// An alias as its row holds it: current, previous (oldest first), keep, version, whether it was rolled back, and the
/// builds passed over.
type AliasRow = (Option<String>, Vec<String>, i32, i64, bool, Vec<String>);

impl DeploymentStore for PgStores {
    async fn add_revision(&self, r: Revision) -> Result<(), DeploymentStoreError> {
        sqlx::query(concat!(
            "INSERT INTO revisions (",
            columns!(),
            ") VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)"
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
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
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

    async fn alias(&self, project: &ProjectId) -> Result<ProductionAlias, DeploymentStoreError> {
        let row: Option<AliasRow> = sqlx::query_as(
            "SELECT current, previous, keep, version, rolled_back, passed_over FROM aliases WHERE project = $1",
        )
        .bind(project.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        let Some((current, previous, keep, version, rolled_back, passed_over)) = row else {
            return Ok(ProductionAlias::default());
        };
        let parse = |id: &str| RevisionId::parse(id).map_err(|e| unavailable(corrupt("aliases", e)));
        // One project's own alias, written back as it is read: whole, or not at all.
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
        let by_project = |rows: Vec<Row>| -> HashMap<ProjectId, Revision> {
            readable(rows, revision).into_iter().map(|r| (r.project.clone(), r)).collect()
        };
        let (newest, production) = (by_project(newest), by_project(production));
        Ok(projects
            .iter()
            .map(|project| Standing {
                project: project.clone(),
                newest: newest.get(project).cloned(),
                production: production.get(project).cloned(),
            })
            .collect())
    }

    /// Two reads whatever the number of projects: the newest ready revision of each of their branches, from an index
    /// of ready revisions alone, and what each one's alias serves.
    async fn routed(&self, projects: &[ProjectId]) -> Result<Vec<Routed>, DeploymentStoreError> {
        let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let ready: Vec<Row> = sqlx::query_as(concat!(
            "SELECT ",
            columns!(),
            " FROM (SELECT DISTINCT ON (project, branch) * FROM revisions",
            " WHERE project = ANY($1) AND status = 'ready' ORDER BY project, branch, seq DESC) newest",
            " ORDER BY seq DESC"
        ))
        .bind(&ids)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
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
