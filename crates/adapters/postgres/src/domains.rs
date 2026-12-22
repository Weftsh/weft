use weft_domain::{CustomDomain, ProjectId};
use weft_ports::{DomainStore, DomainStoreError};

use crate::{PgStores, corrupt, is_unique_violation, readable};

fn unavailable(error: impl std::fmt::Display) -> DomainStoreError {
    DomainStoreError::Unavailable(error.to_string())
}

/// A domain read back: stored only after it parsed, so it parses again with no platform domains to refuse.
fn domain(text: &str) -> Result<CustomDomain, DomainStoreError> {
    CustomDomain::parse(text, &[]).map_err(|e| unavailable(corrupt("domains", e)))
}

fn project(text: &str) -> Result<ProjectId, DomainStoreError> {
    ProjectId::parse(text).map_err(|e| unavailable(corrupt("domains", e)))
}

fn owned((name, owner): (String, String)) -> Result<(CustomDomain, ProjectId), DomainStoreError> {
    Ok((domain(&name)?, project(&owner)?))
}

impl DomainStore for PgStores {
    async fn add(&self, project_id: &ProjectId, name: &CustomDomain) -> Result<(), DomainStoreError> {
        let inserted = sqlx::query("INSERT INTO domains (domain, project) VALUES ($1, $2)")
            .bind(name.as_str())
            .bind(project_id.as_str())
            .execute(&self.pool)
            .await;
        match inserted {
            Ok(_) => Ok(()),
            Err(error) if is_unique_violation(&error) => {
                let (owner,): (String,) = sqlx::query_as("SELECT project FROM domains WHERE domain = $1")
                    .bind(name.as_str())
                    .fetch_one(&self.pool)
                    .await
                    .map_err(unavailable)?;
                Err(DomainStoreError::Taken { domain: name.clone(), project: project(&owner)? })
            }
            Err(error) => Err(unavailable(error)),
        }
    }

    async fn remove(&self, project_id: &ProjectId, name: &CustomDomain) -> Result<bool, DomainStoreError> {
        let done = sqlx::query("DELETE FROM domains WHERE domain = $1 AND project = $2")
            .bind(name.as_str())
            .bind(project_id.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(done.rows_affected() > 0)
    }

    async fn move_to(
        &self,
        name: &CustomDomain,
        from: &ProjectId,
        to: &ProjectId,
    ) -> Result<bool, DomainStoreError> {
        // One statement: the row moves only while `from` holds it, so of two moves from one holder, one moves it.
        let done = sqlx::query("UPDATE domains SET project = $3 WHERE domain = $1 AND project = $2")
            .bind(name.as_str())
            .bind(from.as_str())
            .bind(to.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(done.rows_affected() > 0)
    }

    async fn holder(&self, name: &CustomDomain) -> Result<Option<ProjectId>, DomainStoreError> {
        let owner: Option<String> = sqlx::query_scalar("SELECT project FROM domains WHERE domain = $1")
            .bind(name.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;
        owner.as_deref().map(project).transpose()
    }

    async fn list(&self, project_id: &ProjectId) -> Result<Vec<CustomDomain>, DomainStoreError> {
        let rows: Vec<(String,)> =
            sqlx::query_as("SELECT domain FROM domains WHERE project = $1 ORDER BY domain")
                .bind(project_id.as_str())
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(readable(rows, |(d,)| domain(&d)))
    }

    async fn all(&self) -> Result<Vec<(CustomDomain, ProjectId)>, DomainStoreError> {
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT domain, project FROM domains ORDER BY domain")
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(readable(rows, owned))
    }

    async fn of_projects(
        &self,
        projects: &[ProjectId],
    ) -> Result<Vec<(CustomDomain, ProjectId)>, DomainStoreError> {
        let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT domain, project FROM domains WHERE project = ANY($1) ORDER BY domain")
                .bind(&ids)
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(readable(rows, owned))
    }
}
