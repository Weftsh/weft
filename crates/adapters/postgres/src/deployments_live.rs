//! A build that finished goes live, unless its project was stopped since it was asked for (`Ends` in
//! `specs/tla/ProjectStop.tla`), and what else writes an alias.
//!
//! The stop is compared in the statement that writes, which holds the project's row for it: a stop takes that row first
//! (`crate::project_stops`), so whichever has it first counts, and a statement that waited for a stop compares the row as
//! that left it. A plain subquery would read the project as it was when the statement began. The row comes before the
//! deployment's and the alias's, in the order that deleting a project takes them.

use sqlx::Postgres;
use sqlx::postgres::PgArguments;
use sqlx::query::Query;
use weft_domain::{PassedByStop, ProductionAlias, ProjectId, Revision, RevisionId, without_nul};
use weft_ports::{DeploymentStoreError, ProjectStore as _};

use crate::PgStores;
use crate::deployments_row::unavailable;

/// `lets`: a row if a stop of the project `$1` lets its deployment `$revision`, asked for after `$stops` stops, go live
/// (`Project::lets_go_live`).
macro_rules! lets {
    ($revision:literal, $stops:literal) => {
        concat!(
            "WITH lets AS (SELECT 1 FROM projects WHERE id = $1 AND stops = ",
            $stops,
            " AND (stopped_at IS NULL OR stop_starts_with = ",
            $revision,
            ") FOR SHARE) "
        )
    };
}

/// What `SET_STATUS` writes of a build that ended ready.
pub(crate) const MAKE_READY: &str = concat!(
    lets!("$2", "$3"),
    "UPDATE revisions SET status = 'ready', failure = NULL, warnings = $4, commit_sha = COALESCE(commit_sha, $5), \
     commit_message = COALESCE(commit_message, $6) WHERE project = $1 AND id = $2 AND EXISTS (SELECT 1 FROM lets)"
);

/// The compare-and-set of an alias that has a row: as every promote and rollback but a project's first writes it.
pub(crate) const MOVE_ALIAS: &str = "UPDATE aliases SET current = $2, previous = $3, keep = $4, version = $5, rolled_back = $7, \
     passed_over = $8 WHERE project = $1 AND version = $6";

macro_rules! or_move_it {
    () => {
        " ON CONFLICT (project) DO UPDATE SET current = EXCLUDED.current, previous = EXCLUDED.previous, \
         keep = EXCLUDED.keep, version = EXCLUDED.version, rolled_back = EXCLUDED.rolled_back, \
         passed_over = EXCLUDED.passed_over WHERE aliases.version = $6"
    };
}

/// The compare-and-set of an alias that may have no row yet, which counts as version 0.
const FIRST_ALIAS: &str = concat!(
    "INSERT INTO aliases (project, current, previous, keep, version, rolled_back, passed_over) \
     VALUES ($1, $2, $3, $4, $5, $7, $8)",
    or_move_it!()
);

/// That of either, for a build that goes live by itself.
pub(crate) const PUT_LIVE: &str = concat!(
    lets!("$9", "$10"),
    "INSERT INTO aliases (project, current, previous, keep, version, rolled_back, passed_over) \
     SELECT $1, $2, $3, $4, $5, $7, $8 FROM lets \
     WHERE $6::bigint = 0 OR EXISTS (SELECT 1 FROM aliases WHERE project = $1)",
    or_move_it!()
);

const SET_WARNINGS: &str = "UPDATE revisions SET warnings = $3 WHERE project = $1 AND id = $2";

/// `sql` with `$1` to `$8`: `alias` of `project`, read at `read_at`.
fn of_alias<'q>(
    sql: &'static str,
    project: &'q ProjectId,
    alias: &'q ProductionAlias,
    read_at: u64,
) -> Result<Query<'q, Postgres, PgArguments>, DeploymentStoreError> {
    let ids = |ids: &[RevisionId]| ids.iter().map(ToString::to_string).collect::<Vec<_>>();
    Ok(sqlx::query(sql)
        .bind(project.as_str())
        .bind(alias.current().map(RevisionId::as_str))
        .bind(ids(alias.previous()))
        .bind(i32::try_from(alias.keep()).unwrap_or(i32::MAX))
        .bind(i64::try_from(alias.version()).map_err(unavailable)?)
        .bind(i64::try_from(read_at).map_err(unavailable)?)
        .bind(alias.rolled_back())
        .bind(ids(alias.passed_over())))
}

/// Writes `alias` if the stored one is still at `read_at`, alone or in the transaction `to` belongs to.
pub(crate) async fn save_alias(
    to: impl sqlx::PgExecutor<'_>,
    project: &ProjectId,
    alias: &ProductionAlias,
    read_at: u64,
) -> Result<(), DeploymentStoreError> {
    let sql = if read_at == 0 { FIRST_ALIAS } else { MOVE_ALIAS };
    let done = of_alias(sql, project, alias, read_at)?.execute(to).await.map_err(unavailable)?;
    if done.rows_affected() == 0 { Err(DeploymentStoreError::Conflict) } else { Ok(()) }
}

/// As its row has it (`crate::deployments::add`).
fn stops(built: &Revision) -> i64 {
    i64::try_from(built.stops).unwrap_or(i64::MAX)
}

fn warnings(built: &Revision) -> Vec<String> {
    built.warnings.iter().cloned().map(without_nul).collect()
}

impl PgStores {
    pub(crate) async fn ready_unless_stopped(
        &self,
        built: &Revision,
    ) -> Result<Result<(), PassedByStop>, DeploymentStoreError> {
        let done = sqlx::query(MAKE_READY)
            .bind(built.project.as_str())
            .bind(built.id.as_str())
            .bind(stops(built))
            .bind(warnings(built))
            .bind(&built.commit)
            .bind(built.commit_message.clone().map(without_nul))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        self.or_why(done.rows_affected() > 0, built).await
    }

    pub(crate) async fn live_unless_stopped(
        &self,
        built: &Revision,
        alias: &ProductionAlias,
        read_at: u64,
    ) -> Result<Result<(), PassedByStop>, DeploymentStoreError> {
        let done = of_alias(PUT_LIVE, &built.project, alias, read_at)?
            .bind(built.id.as_str())
            .bind(stops(built))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        self.or_why(done.rows_affected() > 0, built).await
    }

    /// Why a write of `built` was refused, if it was not `written`: a stop, its project or itself gone, or else what the
    /// write rested on has changed, and whoever asked reads it again.
    async fn or_why(
        &self,
        written: bool,
        built: &Revision,
    ) -> Result<Result<(), PassedByStop>, DeploymentStoreError> {
        if written {
            return Ok(Ok(()));
        }
        let gone = || DeploymentStoreError::UnknownRevision(built.id.clone());
        let project = self.by_id(&built.project).await.map_err(unavailable)?.ok_or_else(gone)?;
        if let Err(why) = project.lets_go_live(built) {
            return Ok(Err(why));
        }
        let there = weft_ports::DeploymentStore::revision(self, &built.project, &built.id).await?;
        Err(there.map_or_else(gone, |_| DeploymentStoreError::Conflict))
    }

    pub(crate) async fn passed_over(
        &self,
        built: &Revision,
        alias: &ProductionAlias,
        read_at: u64,
    ) -> Result<(), DeploymentStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let done = sqlx::query(SET_WARNINGS)
            .bind(built.project.as_str())
            .bind(built.id.as_str())
            .bind(warnings(built))
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        if done.rows_affected() == 0 {
            return Err(DeploymentStoreError::UnknownRevision(built.id.clone()));
        }
        save_alias(&mut *tx, &built.project, alias, read_at).await?;
        tx.commit().await.map_err(unavailable)
    }
}

#[cfg(test)]
#[path = "tests_deployments_live.rs"]
mod tests;
