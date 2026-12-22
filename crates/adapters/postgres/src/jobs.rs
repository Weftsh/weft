//! The job queue. Every change reads the job's row with `FOR UPDATE`, applies the domain's lease rules
//! (`weft_domain::Lease`) and writes it back in the same transaction, so two control-plane instances can
//! never both hand out, renew or finish one job. Claiming skips rows another transaction holds.

use std::time::Duration;

use sqlx::postgres::PgRow;
use sqlx::{Postgres, Row, Transaction};
use weft_domain::{
    Job, JobId, JobKind, JobState, Lease, ProjectId, Rebuild, RepoRef, RevisionId, RootDirectory, RunCommand,
    ServerId, Timestamp,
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

fn unavailable(error: impl std::fmt::Display) -> JobQueueError {
    JobQueueError::Unavailable(error.to_string())
}

fn number(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn count(row: &PgRow, column: &str) -> Result<u32, JobQueueError> {
    let value: i32 = row.try_get(column).map_err(unavailable)?;
    u32::try_from(value).map_err(|e| unavailable(corrupt("jobs", e)))
}

fn read_job(row: &PgRow) -> Result<Job, JobQueueError> {
    let text = |column: &str| -> Result<String, JobQueueError> { row.try_get(column).map_err(unavailable) };
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("jobs", e));
    let holder: Option<String> = row.try_get("holder").map_err(unavailable)?;
    let holder = holder.as_deref().map(ServerId::parse).transpose().map_err(|e| bad(&e))?;
    let state = match text("state")?.as_str() {
        "queued" => JobState::Queued,
        "leased" => {
            let until: Option<i64> = row.try_get("lease_until").map_err(unavailable)?;
            JobState::Leased {
                server: holder.clone().ok_or_else(|| bad(&"a lease with no holder"))?,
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
            // Kept once the job has ended (the release before this one cleared it).
            ended_by: holder.filter(|_| matches!(state, JobState::Succeeded | JobState::Failed { .. })),
            state,
            attempts: count(row, "attempts")?,
            max_attempts: count(row, "max_attempts")?,
            renewals: count(row, "renewals")?,
            max_renewals: count(row, "max_renewals")?,
        },
        created_at: timestamp(row.try_get("created_at").map_err(unavailable)?),
    })
}

/// Writes a job's lease back, inside the transaction that read it.
async fn write(tx: &mut Transaction<'_, Postgres>, job: &Job) -> Result<(), JobQueueError> {
    let ended_by = job.lease.ended_by.as_ref();
    let (state, holder, until, reason) = match &job.lease.state {
        JobState::Queued => ("queued", None, None, None),
        JobState::Leased { server, until } => ("leased", Some(server), Some(millis(*until)), None),
        JobState::Succeeded => ("succeeded", ended_by, None, None),
        JobState::Failed { reason } => ("failed", ended_by, None, Some(reason.clone())),
    };
    sqlx::query(
        "UPDATE jobs SET state = $2, holder = $3, lease_until = $4, reason = $5, attempts = $6, renewals = $7 \
         WHERE id = $1",
    )
    .bind(job.id.as_str())
    .bind(state)
    .bind(holder.map(ServerId::as_str))
    .bind(until)
    .bind(reason)
    .bind(number(job.lease.attempts))
    .bind(number(job.lease.renewals))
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
        write(&mut tx, &found).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(found)
    }
}

impl PgStores {
    /// Adds the job unless its work is there already, or a rebuild of the same folder is still queued or
    /// running (`jobs_one_pending`, a partial unique index): either conflict leaves the table as it was.
    async fn insert_job(&self, job: &Job, key: &str, pending: Option<&str>) -> Result<(), JobQueueError> {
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
                JobKind::Run { .. } => return self.insert_run(job, key).await,
            };
        sqlx::query(
            "INSERT INTO jobs (id, work_key, kind, project, revision, repo, branch, commit_sha, state, attempts, \
             max_attempts, renewals, max_renewals, created_at, root_directory, rebuild_server, rebuild_folder, \
             rebuild_round, pending_key, environment, pushed, ahead) \
             VALUES ($1, $2, 'build', $3, $4, $5, $6, $7, 'queued', 0, $8, 0, $9, $10, $11, $12, $13, $14, $15, \
             $16, $17, $18) \
             ON CONFLICT DO NOTHING",
        )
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
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }
}

impl PgStores {
    /// Adds a run (decision 0083) unless its work is there already: its command and its server in columns of their
    /// own, and no repository or branch.
    async fn insert_run(&self, job: &Job, key: &str) -> Result<(), JobQueueError> {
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

impl JobQueue for PgStores {
    /// Inserts, then reads back the job that stands for the work: the same key first, else the rebuild of the
    /// same folder still pending. One that finished between the two leaves neither, so the insert is tried
    /// again; three changes in a row under one rebuild is a queue in trouble.
    async fn enqueue(&self, job: Job) -> Result<Job, JobQueueError> {
        let (key, pending) = (job.kind.idempotency_key(), job.kind.pending_key());
        for _ in 0..3 {
            self.insert_job(&job, &key, pending.as_deref()).await?;
            let row = sqlx::query(concat!(
                "SELECT ",
                columns!(),
                " FROM jobs WHERE work_key = $1 OR (pending_key = $2 AND state IN ('queued', 'leased')) \
                 ORDER BY work_key = $1 DESC LIMIT 1"
            ))
            .bind(&key)
            .bind(pending.as_deref())
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;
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
        now: Timestamp,
        lease: Duration,
        eligible: &(dyn Fn(&Job) -> bool + Sync),
    ) -> Result<Option<Job>, JobQueueError> {
        for candidate in self.waiting(now).await?.into_iter().filter(|job| eligible(job)) {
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
                write(&mut tx, &job).await?;
                tx.commit().await.map_err(unavailable)?;
                return Ok(Some(job));
            }
            tx.commit().await.map_err(unavailable)?;
        }
        Ok(None)
    }

    async fn waiting(&self, now: Timestamp) -> Result<Vec<Job>, JobQueueError> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM jobs WHERE state IN ('queued', 'leased') ORDER BY seq"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        let mut waiting = Vec::new();
        for row in &rows {
            let job = read_job(row)?;
            if job.lease.claimable(now) {
                waiting.push(job);
            }
        }
        Ok(waiting)
    }

    async fn renew(
        &self,
        id: &JobId,
        server: &ServerId,
        now: Timestamp,
        lease: Duration,
    ) -> Result<(), JobQueueError> {
        self.change(id, |job| Ok(job.lease.renew(server, now, lease)?)).await.map(|_| ())
    }

    async fn finish(
        &self,
        id: &JobId,
        server: &ServerId,
        now: Timestamp,
        outcome: Result<(), String>,
    ) -> Result<Job, JobQueueError> {
        self.change(id, |job| Ok(job.lease.finish(server, now, outcome)?)).await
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
            let mut candidate = read_job(row)?;
            if candidate.lease.expire(now) {
                write(&mut tx, &candidate).await?;
                expired.push(candidate);
            }
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(expired)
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
