//! Deleting a project and everything kept for it (decision 0193), in one transaction: the project row is locked
//! first, so two deletions of one project leave one that deleted it, and a child row written for it meanwhile is
//! either deleted with it or refused by the request that finds the project gone.

use weft_domain::{ProjectId, ProjectSlug, TeamId};
use weft_ports::ProjectStoreError;

use crate::PgStores;
use crate::corrupt;

fn unavailable(error: impl std::fmt::Display) -> ProjectStoreError {
    ProjectStoreError::Unavailable(error.to_string())
}

/// Every statement that deletes the rows kept for a project, by its id.
pub(crate) const BY_ID: &[&str] = &[
    "DELETE FROM revisions WHERE project = $1",
    "DELETE FROM aliases WHERE project = $1",
    "DELETE FROM jobs WHERE project = $1",
    "DELETE FROM env_vars WHERE project = $1",
    "DELETE FROM log_lines WHERE project = $1",
    "DELETE FROM build_log_lines WHERE project = $1",
    "DELETE FROM domains WHERE project = $1",
    "DELETE FROM bypass_tokens WHERE project = $1",
    "DELETE FROM placements WHERE project = $1",
    "DELETE FROM metric_minutes WHERE project = $1",
    "DELETE FROM uptime_checks WHERE project = $1",
    "DELETE FROM uptime_standing WHERE project = $1",
    "DELETE FROM uptime_outages WHERE project = $1",
    "DELETE FROM background_jobs WHERE project = $1",
    "DELETE FROM moves WHERE project = $1",
    "DELETE FROM disk_writes WHERE project = $1",
    // One in the team's bucket is found by its record alone, so that stays, as nobody's deploy, for the uploads' sweep.
    "DELETE FROM uploads WHERE project = $1 AND place = 'control-plane'",
    "UPDATE uploads SET deployed = NULL WHERE project = $1",
    "DELETE FROM app_states WHERE project = $1",
    "DELETE FROM network_projects WHERE project = $1",
    "DELETE FROM spreads WHERE project = $1",
    "DELETE FROM share_links WHERE project = $1",
    "DELETE FROM app_key_rotations WHERE project = $1",
    "DELETE FROM app_key_given WHERE project = $1",
    "DELETE FROM named_accounts WHERE project = $1",
    "DELETE FROM abuse_reports WHERE project = $1",
    "DELETE FROM takedowns WHERE project = $1",
    "DELETE FROM marketplace_links WHERE project = $1",
];

/// What deleting a project removed beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectGone {
    /// The custom domains that pointed at it.
    pub domains: Vec<String>,
}

impl PgStores {
    /// Deletes the team's project `name` and every row kept for it, in one transaction; `None` when the team has
    /// no project of that name (another team's is never found).
    pub async fn delete_project(
        &self,
        team: &TeamId,
        name: &ProjectSlug,
    ) -> Result<Option<ProjectGone>, ProjectStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let found: Option<(String,)> =
            sqlx::query_as("SELECT id FROM projects WHERE team = $1 AND name = $2 FOR UPDATE")
                .bind(team.as_str())
                .bind(name.as_str())
                .fetch_optional(&mut *tx)
                .await
                .map_err(unavailable)?;
        let Some((id,)) = found else {
            return Ok(None);
        };
        let id = ProjectId::parse(&id).map_err(|e| unavailable(corrupt("projects", e)))?;
        let domains: Vec<(String,)> =
            sqlx::query_as("SELECT domain FROM domains WHERE project = $1 ORDER BY domain")
                .bind(id.as_str())
                .fetch_all(&mut *tx)
                .await
                .map_err(unavailable)?;
        for statement in BY_ID {
            sqlx::query(*statement).bind(id.as_str()).execute(&mut *tx).await.map_err(unavailable)?;
        }
        // An agent token reaches one project by name: left, it would reach a new project given the name.
        sqlx::query("DELETE FROM api_tokens WHERE team = $1 AND agent_project = $2")
            .bind(team.as_str())
            .bind(name.as_str())
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        sqlx::query("DELETE FROM projects WHERE id = $1")
            .bind(id.as_str())
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(Some(ProjectGone { domains: domains.into_iter().map(|(d,)| d).collect() }))
    }
}
