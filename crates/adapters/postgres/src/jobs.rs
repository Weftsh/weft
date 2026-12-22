//! The job queue. Every change reads the job's row with `FOR UPDATE`, applies the domain's lease rules
//! (`weft_domain::Lease`) and writes it back in the same transaction, so two control-plane instances can
//! never both hand out, renew or finish one job. Claiming skips rows another transaction holds.

use std::time::Duration;

use sqlx::postgres::PgRow;
use sqlx::{Postgres, Row, Transaction};
use weft_domain::{
    Job, JobId, JobKind, JobState, Lease, MOST_WAITING_JOBS, ProjectId, Rebuild, RepoRef, RevisionId,
    RootDirectory, RunCommand, ServerId, Timestamp,
};
use weft_ports::{JobQueue, JobQueueError};

use crate::{PgStores, corrupt, millis, timestamp};

/// The columns a job is read from, as a macro so every query stays a literal `concat!` builds.
macro_rules! columns {
    () => {
        "id, kind, project, revision, repo, branch, commit_sha, root_directory, state, holder, lease_until, \
         reason, attempts, max_attempts, renewals, max_renewals, created_at, rebuild_server, rebuild_folder, \
         rebuild_round, environment, pushed, command, run_server, ahead"
    };
}

#[path = "jobs_run.rs"]
mod run;
#[path = "jobs_told.rs"]
mod told;

/// The rebuild a row is, if it is one: the server it is for, the data folder that asked and the round it
/// asked in (0 for one queued before rounds).
fn again(row: &PgRow) -> Result<Option<Rebuild>, JobQueueError> {
    let server: Option<String> = row.try_get("rebuild_server").map_err(unavailable)?;
    let folder: Option<String> = row.try_get("rebuild_folder").map_err(unavailable)?;
    let round: Option<i64> = row.try_get("rebuild_round").map_err(unavailable)?;
    match (server, folder) {
        (Some(server), Some(folder)) => {
            let server = ServerId::parse(&server).map_err(|e| JobQueueError::Unavailable(e.to_string()))?;
            let round = u64::try_from(round.unwrap_or(0)).map_err(|e| unavailable(corrupt("jobs", e)))?;
            Ok(Some(Rebuild { server, folder, round }))
        }
        _ => Ok(None),
    }
}

pub(crate) fn unavailable(error: impl std::fmt::Display) -> JobQueueError {
    JobQueueError::Unavailable(error.to_string())
}

pub(crate) fn number(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn count(row: &PgRow, column: &str) -> Result<u32, JobQueueError> {
    let value: i32 = row.try_get(column).map_err(unavailable)?;
    u32::try_from(value).map_err(|e| unavailable(corrupt("jobs", e)))
}

fn read_job(row: &PgRow) -> Result<Job, JobQueueError> {
    let text = |column: &str| -> Result<String, JobQueueError> { row.try_get(column).map_err(unavailable) };
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("jobs", e));
    let state = match text("state")?.as_str() {
        "queued" => JobState::Queued,
        "leased" => {
            let holder: Option<String> = row.try_get("holder").map_err(unavailable)?;
            let until: Option<i64> = row.try_get("lease_until").map_err(unavailable)?;
            JobState::Leased {
                server: ServerId::parse(&holder.unwrap_or_default()).map_err(|e| bad(&e))?,
                until: timestamp(until.unwrap_or(0)),
            }
        }
        "succeeded" => JobState::Succeeded,
        "failed" => JobState::Failed {
            reason: row.try_get::<Option<String>, _>("reason").map_err(unavailable)?.unwrap_or_default(),
        },
        other => return Err(bad(&format!("state `{other}`"))),
    };
    let kind = match text("kind")?.as_str() {
        "build" => JobKind::Build {
            project: ProjectId::parse(&text("project")?).map_err(|e| bad(&e))?,
            revision: RevisionId::parse(&text("revision")?).map_err(|e| bad(&e))?,
            repo: RepoRef::parse(&text("repo")?).map_err(|e| bad(&e))?,
            environment: crate::environment(
                row.try_get::<Option<String>, _>("environment").map_err(unavailable)?.as_deref(),
                &text("branch")?,
            )
            .map_err(|e| bad(&e))?,
            branch: text("branch")?,
            commit: row.try_get("commit_sha").map_err(unavailable)?,
            root: RootDirectory::parse(
                &row.try_get::<Option<String>, _>("root_directory").map_err(unavailable)?.unwrap_or_default(),
            )
            .map_err(|e| bad(&e))?,
            pushed: row.try_get("pushed").map_err(unavailable)?,
            again: again(row)?,
            ahead: row.try_get("ahead").map_err(unavailable)?,
        },
        "run" => {
            let optional = |column: &str| -> Result<String, JobQueueError> {
                Ok(row.try_get::<Option<String>, _>(column).map_err(unavailable)?.unwrap_or_default())
            };
            JobKind::Run {
                run: JobId::parse(&text("id")?).map_err(|e| bad(&e))?,
                project: ProjectId::parse(&text("project")?).map_err(|e| bad(&e))?,
                revision: RevisionId::parse(&text("revision")?).map_err(|e| bad(&e))?,
                environment: crate::environment(Some(&optional("environment")?), "").map_err(|e| bad(&e))?,
                command: RunCommand::parse(&optional("command")?).map_err(|e| bad(&e))?,
                server: ServerId::parse(&optional("run_server")?).map_err(|e| bad(&e))?,
            }
        }
        other => return Err(bad(&format!("kind `{other}`"))),
    };
    Ok(Job {
        id: JobId::parse(&text("id")?).map_err(|e| bad(&e))?,
        kind,
        lease: Lease {
            state,
            attempts: count(row, "attempts")?,
            max_attempts: count(row, "max_attempts")?,
            renewals: count(row, "renewals")?,
            max_renewals: count(row, "max_renewals")?,
        },
        created_at: timestamp(row.try_get("created_at").map_err(unavailable)?),
    })
}

/// The job in `row`, one of many: one that does not read back is said and passed over, so that it holds up only
/// itself, never every other job read with it.
fn readable(row: &PgRow) -> Option<Job> {
    read_job(row)
        .inspect_err(|error| {
            let id: String = row.try_get("id").unwrap_or_default();
            tracing::error!(job = %id, %error, "a job in the queue cannot be read: passed over");
        })
        .ok()
}

/// Writes a job's lease back, inside the transaction that read it. A deploy's build that has ended is untold from now on
/// (`jobs_told.rs`).
async fn write(tx: &mut Transaction<'_, Postgres>, job: &Job, now: Timestamp) -> Result<(), JobQueueError> {
    let untold = job.kind.is_deploy() && job.lease.outcome().is_some();
    let (state, holder, until, reason) = match &job.lease.state {
        JobState::Queued => ("queued", None, None, None),
        JobState::Leased { server, until } => {
            ("leased", Some(server.to_string()), Some(millis(*until)), None)
        }
        JobState::Succeeded => ("succeeded", None, None, None),
        JobState::Failed { reason } => ("failed", None, None, Some(reason.clone())),
    };
    sqlx::query(
        "UPDATE jobs SET state = $2, holder = $3, lease_until = $4, reason = $5, attempts = $6, renewals = $7, \
         untold_since = $8 WHERE id = $1",
    )
    .bind(job.id.as_str())
    .bind(state)
    .bind(holder)
    .bind(until)
    .bind(reason)
    .bind(number(job.lease.attempts))
    .bind(number(job.lease.renewals))
    .bind(untold.then(|| millis(now)))
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

impl PgStores {
    /// Locks one job's row, applies `change` to it and writes it back, all in one transaction.
    async fn change(
        &self,
        id: &JobId,
        now: Timestamp,
        change: impl FnOnce(&mut Job) -> Result<(), JobQueueError>,
    ) -> Result<Job, JobQueueError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let row = sqlx::query(concat!("SELECT ", columns!(), " FROM jobs WHERE id = $1 FOR UPDATE"))
            .bind(id.as_str())
            .fetch_optional(&mut *tx)
            .await
            .map_err(unavailable)?
            .ok_or_else(|| JobQueueError::UnknownJob(id.clone()))?;
        let changed = read_job(&row).and_then(|mut found| change(&mut found).map(|()| found));
        let found = match changed {
            Ok(found) => found,
            Err(refused) => {
                // Let go of the row before answering: dropping the transaction only queues its rollback, and a
                // claim or an expiry straight after this, which skip locked rows, would pass the job by.
                tx.rollback().await.map_err(unavailable)?;
                return Err(refused);
            }
        };
        write(&mut tx, &found, now).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(found)
    }
}

impl JobQueue for PgStores {
    /// Inserts, then reads back the job that stands for the work: the same key first, else the rebuild of the
    /// same folder still pending. One that finished between the two leaves neither, so the insert is tried
    /// again; three changes in a row under one rebuild is a queue in trouble. A job someone asked for is counted
    /// once it is in, among its project's, and taken out again when it is one too many.
    async fn enqueue(&self, job: Job) -> Result<Job, JobQueueError> {
        let (key, pending) = (job.kind.idempotency_key(), job.kind.pending_key());
        for _ in 0..3 {
            let mut tx = self.pool.begin().await.map_err(unavailable)?;
            let project = job.kind.app().0;
            if job.kind.is_asked_for() {
                Self::queueing(&mut tx, project).await?;
            }
            let added = Self::insert_job(&mut tx, &job, &key, pending.as_deref()).await?;
            if added
                && job.kind.is_asked_for()
                && Self::asked_for(&mut *tx, project).await? > MOST_WAITING_JOBS
            {
                tx.rollback().await.map_err(unavailable)?;
                return Err(JobQueueError::Full(MOST_WAITING_JOBS));
            }
            let row = sqlx::query(concat!(
                "SELECT ",
                columns!(),
                " FROM jobs WHERE work_key = $1 OR (pending_key = $2 AND state IN ('queued', 'leased')) \
                 ORDER BY work_key = $1 DESC LIMIT 1"
            ))
            .bind(&key)
            .bind(pending.as_deref())
            .fetch_optional(&mut *tx)
            .await
            .map_err(unavailable)?;
            tx.commit().await.map_err(unavailable)?;
            if let Some(row) = row {
                return read_job(&row);
            }
        }
        Err(JobQueueError::Unavailable(format!("{key} kept changing while it was queued")))
    }

    /// Reads what waits without locking it, then locks one job the caller accepts and checks again that it is
    /// still claimable: a server never holds locks on jobs that are not its own to take.
    async fn claim(
        &self,
        server: &ServerId,
        projects: &[ProjectId],
        now: Timestamp,
        lease: Duration,
        eligible: &(dyn Fn(&Job) -> bool + Sync),
    ) -> Result<Option<Job>, JobQueueError> {
        for candidate in self.waiting(projects, now).await?.into_iter().filter(|job| eligible(job)) {
            let mut tx = self.pool.begin().await.map_err(unavailable)?;
            let row = sqlx::query(concat!(
                "SELECT ",
                columns!(),
                " FROM jobs WHERE id = $1 FOR UPDATE SKIP LOCKED"
            ))
            .bind(candidate.id.as_str())
            .fetch_optional(&mut *tx)
            .await
            .map_err(unavailable)?;
            let Some(row) = row else { continue };
            let mut job = read_job(&row)?;
            if job.lease.claimable(now) {
                job.lease.claim(server, now, lease)?;
                write(&mut tx, &job, now).await?;
                tx.commit().await.map_err(unavailable)?;
                return Ok(Some(job));
            }
            tx.commit().await.map_err(unavailable)?;
        }
        Ok(None)
    }

    async fn open(&self, project: &ProjectId) -> Result<usize, JobQueueError> {
        Self::asked_for(&self.pool, project).await
    }

    async fn waiting(&self, projects: &[ProjectId], now: Timestamp) -> Result<Vec<Job>, JobQueueError> {
        let projects: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM jobs WHERE project = ANY($1) AND state IN ('queued', 'leased') \
             AND (state = 'queued' OR lease_until <= $2) ORDER BY seq"
        ))
        .bind(projects)
        .bind(millis(now))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(rows.iter().filter_map(readable).filter(|job| job.lease.claimable(now)).collect())
    }

    async fn renew(
        &self,
        id: &JobId,
        server: &ServerId,
        now: Timestamp,
        lease: Duration,
    ) -> Result<(), JobQueueError> {
        self.change(id, now, |job| Ok(job.lease.renew(server, now, lease)?)).await.map(|_| ())
    }

    async fn finish(
        &self,
        id: &JobId,
        server: &ServerId,
        now: Timestamp,
        outcome: Result<(), String>,
    ) -> Result<Job, JobQueueError> {
        self.change(id, now, |job| Ok(job.lease.finish(server, now, outcome)?)).await
    }

    async fn expire(&self, now: Timestamp) -> Result<Vec<Job>, JobQueueError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM jobs WHERE state = 'leased' AND lease_until <= $1 ORDER BY seq FOR UPDATE SKIP LOCKED"
        ))
        .bind(millis(now))
        .fetch_all(&mut *tx)
        .await
        .map_err(unavailable)?;
        let mut expired = Vec::new();
        for row in &rows {
            let Some(mut candidate) = readable(row) else { continue };
            if candidate.lease.expire(now) {
                write(&mut tx, &candidate, now).await?;
                expired.push(candidate);
            }
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(expired)
    }

    async fn untold(&self, now: Timestamp) -> Result<Vec<Job>, JobQueueError> {
        self.untold_jobs(now).await
    }

    async fn is_told(&self, id: &JobId) -> Result<bool, JobQueueError> {
        self.is_job_told(id).await
    }

    async fn told(&self, id: &JobId) -> Result<(), JobQueueError> {
        self.job_told(id).await
    }

    async fn get(&self, id: &JobId) -> Result<Option<Job>, JobQueueError> {
        let row = sqlx::query(concat!("SELECT ", columns!(), " FROM jobs WHERE id = $1"))
            .bind(id.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;
        row.as_ref().map(read_job).transpose()
    }
}
