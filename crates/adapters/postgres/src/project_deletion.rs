//! Deleting a project and everything kept for it (decision 0193), in one transaction: the project row is locked
//! first, so two deletions of one project leave one that deleted it, and a takedown made meanwhile either stops the
//! deletion or finds the project gone. A placement, a move or a spread is refused for a project that is gone ([`held`]).
//! Any other row may still be written for it by a request that read it before: no table refers to `projects`, so
//! nothing refuses it. [`PgStores::clear_left_behind`] deletes such rows for a day after, by the ids `deleted_projects`
//! keeps.

use weft_domain::{ProjectId, ProjectSlug, TeamId, Timestamp};
use weft_ports::ProjectStoreError;

use crate::{PgStores, corrupt, millis};

fn unavailable(error: impl std::fmt::Display) -> ProjectStoreError {
    ProjectStoreError::Unavailable(error.to_string())
}

/// How long after a project's deletion rows written for it are looked for: far longer than any request that read it
/// before runs, and than an agent goes on sending what it kept of its builds.
const LEFT_BEHIND_MS: u64 = 24 * 60 * 60 * 1000;

/// Every statement that deletes the rows kept for the projects with these ids. Reports of abuse are not among them:
/// they are the operator's record, not the team's, and say which project they were about once it is gone.
pub(crate) const BY_ID: &[&str] = &[
    "DELETE FROM revisions WHERE project = ANY($1)",
    "DELETE FROM aliases WHERE project = ANY($1)",
    "DELETE FROM preview_removals WHERE project = ANY($1)",
    // In the order they were queued, a deploy's before its prebuild's, as a claim locks the two (`jobs_beside.rs`).
    "DELETE FROM jobs WHERE id IN (SELECT id FROM jobs WHERE project = ANY($1) ORDER BY seq FOR UPDATE)",
    "DELETE FROM env_vars WHERE project = ANY($1)",
    "DELETE FROM log_lines WHERE project = ANY($1)",
    "DELETE FROM build_log_lines WHERE project = ANY($1)",
    "DELETE FROM domains WHERE project = ANY($1)",
    "DELETE FROM bypass_tokens WHERE project = ANY($1)",
    "DELETE FROM placements WHERE project = ANY($1)",
    "DELETE FROM metric_minutes WHERE project = ANY($1)",
    // The standing before the checks, as keeping a check locks the two (`uptime_unchanged.rs`).
    "DELETE FROM uptime_standing WHERE project = ANY($1)",
    "DELETE FROM uptime_checks WHERE project = ANY($1)",
    "DELETE FROM uptime_outages WHERE project = ANY($1)",
    "DELETE FROM background_jobs WHERE project = ANY($1)",
    "DELETE FROM moves WHERE project = ANY($1)",
    "DELETE FROM disk_writes WHERE project = ANY($1)",
    // One in the team's bucket is found by its record alone, so that stays, as nobody's deploy, for the uploads' sweep.
    "DELETE FROM uploads WHERE project = ANY($1) AND place = 'control-plane'",
    "UPDATE uploads SET deployed = NULL WHERE project = ANY($1) AND deployed IS NOT NULL",
    "DELETE FROM app_states WHERE project = ANY($1)",
    "DELETE FROM network_projects WHERE project = ANY($1)",
    "DELETE FROM spreads WHERE project = ANY($1)",
    "DELETE FROM share_links WHERE project = ANY($1)",
    "DELETE FROM app_key_rotations WHERE project = ANY($1)",
    "DELETE FROM app_key_given WHERE project = ANY($1)",
    "DELETE FROM named_accounts WHERE project = ANY($1)",
    "DELETE FROM takedowns WHERE project = ANY($1)",
    "DELETE FROM marketplace_links WHERE project = ANY($1)",
];

/// The project's row held against its deletion, for `held`.
pub(crate) const HOLD: &str = "SELECT 1 FROM projects WHERE id = $1 FOR KEY SHARE";

/// Holds `project`'s row until `tx` ends, so that its deletion comes wholly before what `tx` writes for it or after
/// (`specs/tla/GoneProject.tla`): false when it was deleted. The second look is a statement of its own, since one that
/// waited for the deletion still sees what there was before it.
pub(crate) async fn held(tx: &mut sqlx::PgConnection, project: &ProjectId) -> Result<bool, sqlx::Error> {
    let there: Option<(i32,)> = sqlx::query_as(HOLD).bind(project.as_str()).fetch_optional(&mut *tx).await?;
    if there.is_some() {
        return Ok(true);
    }
    sqlx::query_scalar("SELECT NOT EXISTS (SELECT 1 FROM deleted_projects WHERE id = $1)")
        .bind(project.as_str())
        .fetch_one(tx)
        .await
}

/// What came of deleting a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deletion {
    /// The team has no project of that name.
    NoProject,
    /// The operator took it down: it stays, with the takedown, until it is put back.
    TakenDown,
    /// It is gone, with the custom domains that pointed at it.
    Gone { domains: Vec<String> },
}

impl PgStores {
    /// Deletes the team's project `name` and every row kept for it, in one transaction, unless it is taken down;
    /// another team's project is never found.
    pub async fn delete_project(
        &self,
        team: &TeamId,
        name: &ProjectSlug,
        at: Timestamp,
    ) -> Result<Deletion, ProjectStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let found: Option<(String,)> =
            sqlx::query_as("SELECT id FROM projects WHERE team = $1 AND name = $2 FOR UPDATE")
                .bind(team.as_str())
                .bind(name.as_str())
                .fetch_optional(&mut *tx)
                .await
                .map_err(unavailable)?;
        let Some((id,)) = found else {
            return Ok(Deletion::NoProject);
        };
        let id = ProjectId::parse(&id).map_err(|e| unavailable(corrupt("projects", e)))?;
        let down: Option<(i32,)> = sqlx::query_as("SELECT 1 FROM takedowns WHERE project = $1 AND down")
            .bind(id.as_str())
            .fetch_optional(&mut *tx)
            .await
            .map_err(unavailable)?;
        if down.is_some() {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(Deletion::TakenDown);
        }
        let domains: Vec<(String,)> =
            sqlx::query_as("SELECT domain FROM domains WHERE project = $1 ORDER BY domain")
                .bind(id.as_str())
                .fetch_all(&mut *tx)
                .await
                .map_err(unavailable)?;
        // Kept before the rotations go with the rest: a new project of this name starts past every key this one had.
        sqlx::query(
            "INSERT INTO deleted_projects (id, team, name, deleted_at, key_floor) SELECT $1, $2, $3, $4, \
             COALESCE((SELECT generation FROM app_key_rotations WHERE project = $1), 0) + 1",
        )
        .bind(id.as_str())
        .bind(team.as_str())
        .bind(name.as_str())
        .bind(millis(at))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        for statement in BY_ID {
            sqlx::query(*statement).bind([id.as_str()]).execute(&mut *tx).await.map_err(unavailable)?;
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
        Ok(Deletion::Gone { domains: domains.into_iter().map(|(d,)| d).collect() })
    }

    /// Deletes what requests that read a project before it was deleted wrote for it after, for each project deleted
    /// within the last day: a job no server claims, a domain nobody holds, a sealed variable nobody can list. It names
    /// projects already gone alone, so any number of control planes may run it at once.
    pub async fn clear_left_behind(&self, now: Timestamp) -> Result<(), ProjectStoreError> {
        let since = Timestamp::from_millis(now.as_millis().saturating_sub(LEFT_BEHIND_MS));
        let gone: Vec<(String,)> = sqlx::query_as("SELECT id FROM deleted_projects WHERE deleted_at > $1")
            .bind(millis(since))
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        if gone.is_empty() {
            return Ok(());
        }
        let gone: Vec<String> = gone.into_iter().map(|(id,)| id).collect();
        for statement in BY_ID {
            sqlx::query(*statement).bind(&gone).execute(&self.pool).await.map_err(unavailable)?;
        }
        // By name, so only while no new project has it, whose tokens these would be.
        sqlx::query(
            "DELETE FROM api_tokens USING deleted_projects gone WHERE gone.id = ANY($1) \
             AND api_tokens.team = gone.team AND api_tokens.agent_project = gone.name AND NOT EXISTS \
             (SELECT 1 FROM projects WHERE projects.team = gone.team AND projects.name = gone.name)",
        )
        .bind(&gone)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    /// Starts a project just made past every production key a deleted project of its team and name had (decision 0187):
    /// a key signs the project's name, so one that leaked, or was rotated away, would open the new one.
    pub(crate) async fn start_past_old_keys(
        tx: &mut sqlx::PgConnection,
        project: &weft_domain::Project,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO app_key_rotations (project, generation, rotated_by, rotated_at) \
             SELECT $1, max(key_floor), 'the deletion of the last project of this name', $4 \
             FROM deleted_projects WHERE team = $2 AND name = $3 HAVING count(*) > 0",
        )
        .bind(project.id.as_str())
        .bind(project.team.as_str())
        .bind(project.name.as_str())
        .bind(millis(project.created_at))
        .execute(tx)
        .await?;
        Ok(())
    }
}
