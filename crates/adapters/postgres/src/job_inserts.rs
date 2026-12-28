//! What puts a job in the queue, inside the transaction that says whether its project has room for it, and the statements
//! that read and write one there (`jobs.rs`).

use sqlx::{Postgres, Transaction};
use weft_domain::{Job, JobKind, ProjectId, RootDirectory};
use weft_ports::JobQueueError;

use crate::jobs::{number, unavailable};
use crate::{PgStores, millis};

/// A project's turn to queue what someone asks for.
pub(crate) const TURN: &str = "SELECT pg_advisory_xact_lock(hashtextextended('jobs:' || $1, 0))";

pub(crate) const ADD_BUILD: &str = "INSERT INTO jobs (id, work_key, kind, project, revision, repo, branch, commit_sha, state, attempts, \
     max_attempts, renewals, max_renewals, created_at, root_directory, rebuild_server, rebuild_folder, \
     rebuild_round, pending_key, environment, pushed, ahead) \
     VALUES ($1, $2, 'build', $3, $4, $5, $6, $7, 'queued', 0, $8, 0, $9, $10, $11, $12, $13, $14, $15, \
     $16, $17, $18) \
     ON CONFLICT DO NOTHING";

/// The job that stands for some work: the one of the same key first, else the one still pending for the same.
pub(crate) const STANDS: &str = concat!(
    "SELECT ",
    crate::jobs::job_columns!(),
    " FROM jobs WHERE work_key = $1 OR (pending_key = $2 AND state IN ('queued', 'leased')) \
     ORDER BY work_key = $1 DESC LIMIT 1"
);

/// How much a project has asked for and not ended.
pub(crate) const ASKED_FOR: &str = "SELECT count(*) FROM jobs WHERE project = $1 AND state IN ('queued', 'leased') \
     AND rebuild_folder IS NULL AND NOT ahead";

/// A job by its id.
pub(crate) const BY_ID: &str = concat!("SELECT ", crate::jobs::job_columns!(), " FROM jobs WHERE id = $1");

/// The same, its row locked until the transaction that changes it ends.
pub(crate) const LOCKED: &str =
    concat!("SELECT ", crate::jobs::job_columns!(), " FROM jobs WHERE id = $1 FOR UPDATE");

/// The jobs of the projects `$1` that can be handed out at `$2`: those that wait, and those whose lease ran out.
pub(crate) const WAITING: &str = concat!(
    "SELECT ",
    crate::jobs::job_columns!(),
    " FROM jobs WHERE project = ANY($1) AND state IN ('queued', 'leased') \
     AND (state = 'queued' OR lease_until <= $2) ORDER BY seq"
);

/// Writes a job's lease back.
pub(crate) const WRITE: &str = "UPDATE jobs SET state = $2, holder = $3, lease_until = $4, reason = $5, attempts = $6, renewals = $7, \
     untold_since = $8 WHERE id = $1";

impl PgStores {
    /// Adds the job unless its work is there already, or a rebuild of the same folder is still queued or
    /// running (`jobs_one_pending`, a partial unique index): either conflict leaves the table as it was.
    /// Says whether it was added.
    pub(crate) async fn insert_job(
        tx: &mut Transaction<'_, Postgres>,
        job: &Job,
        key: &str,
        pending: Option<&str>,
    ) -> Result<bool, JobQueueError> {
        let (project, revision, repo, branch, environment, commit, root, pushed, again, ahead) =
            match &job.kind {
                JobKind::Build {
                    project,
                    revision,
                    repo,
                    branch,
                    environment,
                    commit,
                    root,
                    pushed,
                    again,
                    ahead,
                } => (project, revision, repo, branch, environment, commit, root, pushed, again, ahead),
                JobKind::Run { .. } => return Self::insert_run(tx, job, key).await,
            };
        let added = sqlx::query(ADD_BUILD)
            .bind(job.id.as_str())
            .bind(key)
            .bind(project.as_str())
            .bind(revision.as_str())
            .bind(repo.to_string())
            .bind(branch)
            .bind(commit)
            .bind(number(job.lease.max_attempts))
            .bind(number(job.lease.max_renewals))
            .bind(millis(job.created_at))
            .bind(root.as_ref().map(RootDirectory::as_str))
            .bind(again.as_ref().map(|again| again.server.as_str()))
            .bind(again.as_ref().map(|again| again.folder.as_str()))
            .bind(again.as_ref().map(|again| i64::try_from(again.round).unwrap_or(i64::MAX)))
            .bind(pending)
            .bind(environment.as_str())
            .bind(pushed)
            .bind(ahead)
            .execute(&mut **tx)
            .await
            .map_err(unavailable)?;
        Ok(added.rows_affected() > 0)
    }

    /// Adds a run (decision 0083) unless its work is there already: its command and its server in columns of their
    /// own, and no repository or branch.
    async fn insert_run(
        tx: &mut Transaction<'_, Postgres>,
        job: &Job,
        key: &str,
    ) -> Result<bool, JobQueueError> {
        let JobKind::Run { run: _, project, revision, environment, command, server } = &job.kind else {
            return Err(JobQueueError::Unavailable("only a run is added as one".to_owned()));
        };
        let added = sqlx::query(
            "INSERT INTO jobs (id, work_key, kind, project, revision, state, attempts, max_attempts, renewals, \
             max_renewals, created_at, environment, pushed, command, run_server) \
             VALUES ($1, $2, 'run', $3, $4, 'queued', 0, $5, 0, $6, $7, $8, false, $9, $10) \
             ON CONFLICT DO NOTHING",
        )
        .bind(job.id.as_str())
        .bind(key)
        .bind(project.as_str())
        .bind(revision.as_str())
        .bind(number(job.lease.max_attempts))
        .bind(number(job.lease.max_renewals))
        .bind(millis(job.created_at))
        .bind(environment.as_str())
        .bind(command.as_str())
        .bind(server.as_str())
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
        Ok(added.rows_affected() > 0)
    }

    /// Takes the project's turn to queue what someone asks for, so of two at once the second counts the first's.
    pub(crate) async fn queueing(
        tx: &mut Transaction<'_, Postgres>,
        project: &ProjectId,
    ) -> Result<(), JobQueueError> {
        sqlx::query(TURN).bind(project.as_str()).execute(&mut **tx).await.map_err(unavailable)?;
        Ok(())
    }

    /// How much the project has asked for and not ended (`JobKind::is_asked_for`).
    pub(crate) async fn asked_for<'e>(
        within: impl sqlx::PgExecutor<'e>,
        project: &ProjectId,
    ) -> Result<usize, JobQueueError> {
        let open: i64 = sqlx::query_scalar(ASKED_FOR)
            .bind(project.as_str())
            .fetch_one(within)
            .await
            .map_err(unavailable)?;
        Ok(usize::try_from(open).unwrap_or(usize::MAX))
    }
}

#[cfg(test)]
#[path = "job_inserts_tests.rs"]
mod tests;
