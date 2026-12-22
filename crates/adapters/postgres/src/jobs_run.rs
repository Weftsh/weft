//! A run in the queue (decision 0083).

use weft_domain::{Job, JobKind};
use weft_ports::JobQueueError;

use super::{number, unavailable};
use crate::{PgStores, millis};

impl PgStores {
    /// Adds a run (decision 0083) unless its work is there already: its command and its server in columns of their
    /// own, and no repository or branch.
    pub(super) async fn insert_run(&self, job: &Job, key: &str) -> Result<(), JobQueueError> {
        let JobKind::Run { run: _, project, revision, environment, command, server } = &job.kind else {
            return Err(JobQueueError::Unavailable("only a run is added as one".to_owned()));
        };
        sqlx::query(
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
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }
}
