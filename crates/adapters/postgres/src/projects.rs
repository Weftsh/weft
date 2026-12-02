use weft_domain::{Project, ProjectId, ProjectSlug, RepoRef, TeamId};
use weft_ports::{ProjectStore, ProjectStoreError};

use crate::{PgStores, corrupt, is_unique_violation, millis, timestamp};

type Row = (String, String, String, String, i64);

fn project((id, team, name, repo, created_at): Row) -> Result<Project, ProjectStoreError> {
    let bad = |e: &dyn std::fmt::Display| ProjectStoreError::Unavailable(corrupt("projects", e));
    Ok(Project {
        id: ProjectId::parse(&id).map_err(|e| bad(&e))?,
        team: TeamId::parse(&team).map_err(|e| bad(&e))?,
        name: ProjectSlug::parse(&name).map_err(|e| bad(&e))?,
        repo: RepoRef::parse(&repo).map_err(|e| bad(&e))?,
        created_at: timestamp(created_at),
    })
}

fn unavailable(error: impl std::fmt::Display) -> ProjectStoreError {
    ProjectStoreError::Unavailable(error.to_string())
}

impl ProjectStore for PgStores {
    async fn create(&self, project: Project) -> Result<(), ProjectStoreError> {
        let inserted = sqlx::query(
            "INSERT INTO projects (id, team, name, repo, created_at) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(project.id.as_str())
        .bind(project.team.as_str())
        .bind(project.name.as_str())
        .bind(project.repo.to_string())
        .bind(millis(project.created_at))
        .execute(&self.pool)
        .await;
        match inserted {
            Ok(_) => Ok(()),
            Err(error) if is_unique_violation(&error) => Err(ProjectStoreError::NameTaken(project.name)),
            Err(error) => Err(unavailable(error)),
        }
    }

    async fn find(&self, team: &TeamId, name: &ProjectSlug) -> Result<Option<Project>, ProjectStoreError> {
        let row: Option<Row> = sqlx::query_as(
            "SELECT id, team, name, repo, created_at FROM projects WHERE team = $1 AND name = $2",
        )
        .bind(team.as_str())
        .bind(name.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.map(project).transpose()
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<Project>, ProjectStoreError> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT id, team, name, repo, created_at FROM projects WHERE team = $1 ORDER BY name",
        )
        .bind(team.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter().map(project).collect()
    }
}
