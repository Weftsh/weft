use sqlx::{Postgres, Transaction};
use weft_domain::{CustomDomain, MOST_DOMAINS, ProjectId};
use weft_ports::{DomainStore, DomainStoreError, TellsOfDomains, Word};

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

pub(crate) fn owned((name, owner): (String, String)) -> Result<(CustomDomain, ProjectId), DomainStoreError> {
    Ok((domain(&name)?, project(&owner)?))
}

impl PgStores {
    /// A transaction that alone gives `project` domains until it ends, so what it counts at its end is what there is.
    async fn taking_a_domain(
        &self,
        project: &ProjectId,
    ) -> Result<Transaction<'static, Postgres>, DomainStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('domains:' || $1, 0))")
            .bind(project.as_str())
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        Ok(tx)
    }

    /// `DomainStore::move_to`, with `word`, if there is one, in the same step.
    async fn moved(
        &self,
        name: &CustomDomain,
        from: &ProjectId,
        to: &ProjectId,
        word: Option<&Word>,
    ) -> Result<bool, DomainStoreError> {
        // One statement: the row moves only while `from` holds it, so of two moves from one holder, one moves it.
        let mut tx = self.taking_a_domain(to).await?;
        let done = sqlx::query("UPDATE domains SET project = $3 WHERE domain = $1 AND project = $2")
            .bind(name.as_str())
            .bind(from.as_str())
            .bind(to.as_str())
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        if done.rows_affected() == 0 {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(false);
        }
        if let Some(word) = word
            && let Err(error) = crate::tells::say(&mut tx, word).await
        {
            // Asked for, not left to the drop: the domain's row is locked until it is done.
            tx.rollback().await.map_err(unavailable)?;
            return Err(unavailable(error));
        }
        within_the_most(tx, to).await.map(|()| true)
    }
}

/// Keeps what `tx` gave `project` where that leaves it with no more than the most a project has, and undoes it where
/// it does not.
async fn within_the_most(
    mut tx: Transaction<'static, Postgres>,
    project: &ProjectId,
) -> Result<(), DomainStoreError> {
    let (has,): (i64,) = sqlx::query_as("SELECT count(*) FROM domains WHERE project = $1")
        .bind(project.as_str())
        .fetch_one(&mut *tx)
        .await
        .map_err(unavailable)?;
    if usize::try_from(has).map_err(unavailable)? > MOST_DOMAINS {
        tx.rollback().await.map_err(unavailable)?;
        return Err(DomainStoreError::TooMany);
    }
    tx.commit().await.map_err(unavailable)
}

impl DomainStore for PgStores {
    async fn add(&self, project_id: &ProjectId, name: &CustomDomain) -> Result<(), DomainStoreError> {
        let mut tx = self.taking_a_domain(project_id).await?;
        let inserted = sqlx::query("INSERT INTO domains (domain, project) VALUES ($1, $2)")
            .bind(name.as_str())
            .bind(project_id.as_str())
            .execute(&mut *tx)
            .await;
        match inserted {
            Ok(_) => within_the_most(tx, project_id).await,
            Err(error) if is_unique_violation(&error) => {
                tx.rollback().await.map_err(unavailable)?;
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
        self.moved(name, from, to, None).await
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

/// In one transaction (`specs/tla/StepTold.tla`): a write that fails, or a control plane that stops, leaves neither the
/// move nor the word.
impl TellsOfDomains<PgStores> for PgStores {
    async fn move_to_telling(
        &self,
        _: &PgStores,
        name: &CustomDomain,
        from: &ProjectId,
        to: &ProjectId,
        word: Option<&Word>,
    ) -> Result<bool, DomainStoreError> {
        self.moved(name, from, to, word).await
    }
}
