use weft_domain::{Project, ProjectId, ProjectSlug, RepoRef, RootDirectory, TeamId};
use weft_ports::{ProjectStore, ProjectStoreError};

use crate::{PgStores, corrupt, is_unique_violation, millis, timestamp};

/// The columns a project is read from, as a macro so every query stays a literal `concat!` builds.
macro_rules! columns {
    () => {
        "id, team, name, repo, created_at, root_directory"
    };
}

type Row = (String, String, String, String, i64, Option<String>);

fn project((id, team, name, repo, created_at, root): Row) -> Result<Project, ProjectStoreError> {
    let bad = |e: &dyn std::fmt::Display| ProjectStoreError::Unavailable(corrupt("projects", e));
    Ok(Project {
        id: ProjectId::parse(&id).map_err(|e| bad(&e))?,
        team: TeamId::parse(&team).map_err(|e| bad(&e))?,
        name: ProjectSlug::parse(&name).map_err(|e| bad(&e))?,
        repo: RepoRef::parse(&repo).map_err(|e| bad(&e))?,
        root: RootDirectory::parse(&root.unwrap_or_default()).map_err(|e| bad(&e))?,
        created_at: timestamp(created_at),
    })
}

fn unavailable(error: impl std::fmt::Display) -> ProjectStoreError {
    ProjectStoreError::Unavailable(error.to_string())
}

impl ProjectStore for PgStores {
    async fn create(&self, project: Project) -> Result<(), ProjectStoreError> {
        let inserted = sqlx::query(
            "INSERT INTO projects (id, team, name, repo, created_at, root_directory) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(project.id.as_str())
        .bind(project.team.as_str())
        .bind(project.name.as_str())
        .bind(project.repo.to_string())
        .bind(millis(project.created_at))
        .bind(project.root.as_ref().map(RootDirectory::as_str))
        .execute(&self.pool)
        .await;
        match inserted {
            Ok(_) => Ok(()),
            Err(error) if is_unique_violation(&error) => Err(ProjectStoreError::NameTaken(project.name)),
            Err(error) => Err(unavailable(error)),
        }
    }

    async fn find(&self, team: &TeamId, name: &ProjectSlug) -> Result<Option<Project>, ProjectStoreError> {
        let row: Option<Row> =
            sqlx::query_as(concat!("SELECT ", columns!(), " FROM projects WHERE team = $1 AND name = $2"))
                .bind(team.as_str())
                .bind(name.as_str())
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        row.map(project).transpose()
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<Project>, ProjectStoreError> {
        let rows: Vec<Row> =
            sqlx::query_as(concat!("SELECT ", columns!(), " FROM projects WHERE team = $1 ORDER BY name"))
                .bind(team.as_str())
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        rows.into_iter().map(project).collect()
    }

    async fn set_root(
        &self,
        project: &ProjectId,
        root: Option<&RootDirectory>,
    ) -> Result<bool, ProjectStoreError> {
        let updated = sqlx::query("UPDATE projects SET root_directory = $2 WHERE id = $1")
            .bind(project.as_str())
            .bind(root.map(RootDirectory::as_str))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(updated.rows_affected() > 0)
    }
}
