//! The job queue. Every change reads the job's row with `FOR UPDATE`, applies the domain's lease rules
//! (`weft_domain::Lease`) and writes it back in the same transaction, so two control-plane instances can
//! never both hand out, renew or finish one job. Expiring skips rows another transaction holds, as claiming does but for a
//! deploy's job and its prebuild (`jobs_beside.rs`).

use std::collections::BTreeMap;
use std::time::Duration;

use sqlx::{Postgres, Transaction};
use weft_domain::{
    Job, JobId, JobKind, JobState, Lease, MOST_WAITING_JOBS, Prebuild, ProjectId, Rebuild, RepoRef,
    RevisionId, RunCommand, ServerId, Timestamp,
};
use weft_ports::{JobQueue, JobQueueError};

use crate::rows::Columns;
use crate::{PgStores, corrupt, millis, readable, timestamp};

/// The columns a job is read from, as a macro so every query stays a literal `concat!` builds.
macro_rules! columns {
    () => {
        "id, kind, project, revision, repo, branch, commit_sha, root_directory, state, holder, lease_until, \
         reason, attempts, max_attempts, renewals, max_renewals, created_at, rebuild_server, rebuild_folder, \
         rebuild_round, environment, pushed, command, run_server, ahead"
    };
}
pub(crate) use columns as job_columns;

#[path = "jobs_beside.rs"]
mod beside;
#[path = "jobs_leased.rs"]
mod leased;
#[path = "jobs_standing.rs"]
mod standing;
#[path = "jobs_told.rs"]
mod told;
#[path = "jobs_unended.rs"]
mod unended;

pub(crate) use told::untold_before;

/// The rebuild a row is, if it is one: the server it is for, the data folder that asked and the round it
/// asked in (0 for one queued before rounds).
fn again<R: Columns>(row: &R) -> Result<Option<Rebuild>, JobQueueError> {
    let server: Option<String> = row.column("rebuild_server").map_err(unavailable)?;
    let folder: Option<String> = row.column("rebuild_folder").map_err(unavailable)?;
    let round: Option<i64> = row.column("rebuild_round").map_err(unavailable)?;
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

fn count<R: Columns>(row: &R, column: &str) -> Result<u32, JobQueueError> {
    let value: i32 = row.column(column).map_err(unavailable)?;
    u32::try_from(value).map_err(|e| unavailable(corrupt("jobs", e)))
}

/// A job from its row, read by column name: there are more columns than a tuple has.
pub(crate) fn read_job<R: Columns>(row: &R) -> Result<Job, JobQueueError> {
    let text = |column: &str| -> Result<String, JobQueueError> { row.column(column).map_err(unavailable) };
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("jobs", e));
    let holder: Option<String> = row.column("holder").map_err(unavailable)?;
    let holder = holder.as_deref().map(ServerId::parse).transpose().map_err(|e| bad(&e))?;
    let state = match text("state")?.as_str() {
        "queued" => JobState::Queued,
        "leased" => {
            let until: Option<i64> = row.column("lease_until").map_err(unavailable)?;
            JobState::Leased {
                server: holder.clone().ok_or_else(|| bad(&"a lease with no holder"))?,
                until: timestamp(until.unwrap_or(0)),
            }
        }
        "succeeded" => JobState::Succeeded,
        "failed" => JobState::Failed {
            reason: row.column::<Option<String>>("reason").map_err(unavailable)?.unwrap_or_default(),
        },
        other => return Err(bad(&format!("state `{other}`"))),
    };
    let kind = match text("kind")?.as_str() {
        "build" => JobKind::Build {
            project: ProjectId::parse(&text("project")?).map_err(|e| bad(&e))?,
            revision: RevisionId::parse(&text("revision")?).map_err(|e| bad(&e))?,
            repo: RepoRef::parse(&text("repo")?).map_err(|e| bad(&e))?,
            environment: crate::environment(
                row.column::<Option<String>>("environment").map_err(unavailable)?.as_deref(),
                &text("branch")?,
            )
            .map_err(|e| bad(&e))?,
            branch: text("branch")?,
            commit: row.column("commit_sha").map_err(unavailable)?,
            root: crate::projects_fields::root(
                row.column::<Option<String>>("root_directory").map_err(unavailable)?.as_deref(),
            ),
            pushed: row.column("pushed").map_err(unavailable)?,
            again: again(row)?,
            ahead: row.column("ahead").map_err(unavailable)?,
        },
        "run" => {
            let optional = |column: &str| -> Result<String, JobQueueError> {
                Ok(row.column::<Option<String>>(column).map_err(unavailable)?.unwrap_or_default())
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
        created_at: timestamp(row.column("created_at").map_err(unavailable)?),
    })
}

/// Writes a job's lease back, inside the transaction that read it. A deploy's build that has ended is untold from now on
/// (`jobs_told.rs`).
async fn write(tx: &mut Transaction<'_, Postgres>, job: &Job, now: Timestamp) -> Result<(), JobQueueError> {
    let untold = job.kind.is_deploy() && job.lease.outcome().is_some();
    let ended_by = job.lease.ended_by.as_ref();
    let (state, holder, until, reason) = match &job.lease.state {
        JobState::Queued => ("queued", None, None, None),
        JobState::Leased { server, until } => ("leased", Some(server), Some(millis(*until)), None),
        JobState::Succeeded => ("succeeded", ended_by, None, None),
        JobState::Failed { reason } => ("failed", ended_by, None, Some(reason.clone())),
    };
    sqlx::query(
        "UPDATE jobs SET state = $2, holder = $3, lease_until = $4, reason = $5, attempts = $6, renewals = $7, \
         untold_since = $8 WHERE id = $1",
    )
    .bind(job.id.as_str())
    .bind(state)
    .bind(holder.map(ServerId::as_str))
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

    async fn there_already(&self, work: &[&JobKind]) -> Result<BTreeMap<String, Job>, JobQueueError> {
        self.standing_jobs(work).await
    }

    /// Reads what waits without locking it, then locks one job the caller accepts, and the one beside it, and judges
    /// again that it may be handed out: a server never holds locks on jobs that are not its own to take.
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
            let (found, beside) = Self::locked_with_beside(&mut tx, &candidate).await?;
            let given = found.filter(|job| job.may_be_handed_out(beside.as_ref(), now));
            if let Some(mut job) = given {
                job.lease.claim(server, now, lease)?;
                write(&mut tx, &job, now).await?;
                tx.commit().await.map_err(unavailable)?;
                return Ok(Some(job));
            }
            tx.commit().await.map_err(unavailable)?;
        }
        Ok(None)
    }

    async fn close(
        &self,
        id: &JobId,
        server: &ServerId,
        now: Timestamp,
        outcome: Result<(), String>,
    ) -> Result<Option<Job>, JobQueueError> {
        self.close_job(id, server, now, outcome).await
    }

    async fn prebuilds(
        &self,
        projects: &[ProjectId],
        revisions: &[RevisionId],
        now: Timestamp,
    ) -> Result<BTreeMap<RevisionId, Prebuild>, JobQueueError> {
        self.prebuilds_of(projects, revisions, now).await
    }

    async fn unended(&self, projects: &[ProjectId]) -> Result<Vec<Job>, JobQueueError> {
        self.unended_jobs(projects).await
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
        Ok(readable(&rows, read_job).into_iter().filter(|job| job.lease.claimable(now)).collect())
    }

    async fn leased(&self, projects: &[ProjectId], now: Timestamp) -> Result<Vec<Job>, JobQueueError> {
        self.leased_jobs(projects, now).await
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
        for mut candidate in readable(&rows, read_job) {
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

    async fn build_again(&self, id: &JobId, now: Timestamp) -> Result<Job, JobQueueError> {
        self.change(id, now, |job| Ok(job.lease.again()?)).await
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
