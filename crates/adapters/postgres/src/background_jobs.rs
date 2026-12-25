//! Background jobs (decision 0057). Every change reads the job's row with `FOR UPDATE`, applies the domain's
//! delivery rules (`weft_domain::Delivery`) and writes it back in the same transaction, so two control planes can
//! never both hand out or settle one delivery. Claiming skips rows another transaction holds; a project is held to
//! its most waiting jobs under an advisory lock on the project.

use sqlx::postgres::PgRow;
use sqlx::{Postgres, Row, Transaction};
use weft_domain::background_job::{KEEP_DEAD, KEEP_DONE};
use weft_domain::{
    BackgroundJob, BackgroundJobId, Delivery, DeliveryState, JobPath, LastAnswer, Outcome, ProjectId,
    ServerId, TeamId, Timestamp,
};
use weft_ports::{BackgroundJobError, BackgroundJobStore};

use crate::{PgStores, corrupt, millis, readable, timestamp};

/// The columns a job is read from, as a macro so every query stays a literal `concat!` builds.
macro_rules! columns {
    () => {
        "id, team, project, path, payload, created_at, state, due, holder, lease_until, settled_at, attempts, \
         max_attempts, last_at, last_attempt, last_status, last_why"
    };
}

/// The jobs that are neither done nor dead, in the words of the index `background_jobs_open`.
macro_rules! still_open {
    () => {
        "state IN ('waiting', 'delivering')"
    };
}
pub(crate) use still_open;

/// Of the open jobs asked for, when the first comes due or its delivery's lease runs out.
macro_rules! next_time {
    () => {
        "min(CASE WHEN state = 'waiting' THEN due ELSE lease_until END)"
    };
}
pub(crate) use next_time;

pub(crate) fn unavailable(error: impl std::fmt::Display) -> BackgroundJobError {
    BackgroundJobError::Unavailable(error.to_string())
}

fn bad(what: impl std::fmt::Display) -> BackgroundJobError {
    unavailable(corrupt("background_jobs", what))
}

fn number(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn count(row: &PgRow, column: &str) -> Result<u32, BackgroundJobError> {
    let value: i32 = row.try_get(column).map_err(unavailable)?;
    u32::try_from(value).map_err(bad)
}

fn at(row: &PgRow, column: &str) -> Result<Timestamp, BackgroundJobError> {
    let value: Option<i64> = row.try_get(column).map_err(unavailable)?;
    value.map(timestamp).ok_or_else(|| bad(format!("{column} is empty")))
}

fn read_last(row: &PgRow) -> Result<Option<LastAnswer>, BackgroundJobError> {
    let Some(when) = row.try_get::<Option<i64>, _>("last_at").map_err(unavailable)? else { return Ok(None) };
    let attempt: Option<i32> = row.try_get("last_attempt").map_err(unavailable)?;
    let status: Option<i32> = row.try_get("last_status").map_err(unavailable)?;
    let why: Option<String> = row.try_get("last_why").map_err(unavailable)?;
    let outcome = match status {
        Some(status) => Outcome::Answered(u16::try_from(status).map_err(bad)?),
        None => Outcome::Unanswered(why.unwrap_or_default()),
    };
    let attempt = u32::try_from(attempt.unwrap_or(0)).map_err(bad)?;
    Ok(Some(LastAnswer { at: timestamp(when), attempt, outcome }))
}

fn read_job(row: &PgRow) -> Result<BackgroundJob, BackgroundJobError> {
    let text =
        |column: &str| -> Result<String, BackgroundJobError> { row.try_get(column).map_err(unavailable) };
    let state = match text("state")?.as_str() {
        "waiting" => DeliveryState::Waiting { due: at(row, "due")? },
        "delivering" => {
            let holder: Option<String> = row.try_get("holder").map_err(unavailable)?;
            let server = ServerId::parse(&holder.unwrap_or_default()).map_err(bad)?;
            DeliveryState::Delivering { server, until: at(row, "lease_until")? }
        }
        "done" => DeliveryState::Done { at: at(row, "settled_at")? },
        "dead" => DeliveryState::Dead { at: at(row, "settled_at")? },
        other => return Err(bad(format!("state `{other}`"))),
    };
    Ok(BackgroundJob {
        id: BackgroundJobId::parse(&text("id")?).map_err(bad)?,
        team: TeamId::parse(&text("team")?).map_err(bad)?,
        project: ProjectId::parse(&text("project")?).map_err(bad)?,
        path: JobPath::parse(&text("path")?).map_err(bad)?,
        payload: text("payload")?,
        created_at: timestamp(row.try_get("created_at").map_err(unavailable)?),
        delivery: Delivery {
            state,
            attempts: count(row, "attempts")?,
            max_attempts: count(row, "max_attempts")?,
            last: read_last(row)?,
        },
    })
}

/// A delivery's columns as they are written: state, due, holder, lease end, settled.
type StateColumns = (&'static str, Option<i64>, Option<String>, Option<i64>, Option<i64>);

fn state_columns(state: &DeliveryState) -> StateColumns {
    match state {
        DeliveryState::Waiting { due } => ("waiting", Some(millis(*due)), None, None, None),
        DeliveryState::Delivering { server, until } => {
            ("delivering", None, Some(server.to_string()), Some(millis(*until)), None)
        }
        DeliveryState::Done { at } => ("done", None, None, None, Some(millis(*at))),
        DeliveryState::Dead { at } => ("dead", None, None, None, Some(millis(*at))),
    }
}

/// Writes a job's delivery back, inside the transaction that read it.
async fn write(tx: &mut Transaction<'_, Postgres>, job: &BackgroundJob) -> Result<(), BackgroundJobError> {
    let (state, due, holder, until, settled) = state_columns(&job.delivery.state);
    let last = job.delivery.last.as_ref();
    let status = last.and_then(|last| match last.outcome {
        Outcome::Answered(status) => Some(i32::from(status)),
        Outcome::Unanswered(_) => None,
    });
    let why = last.and_then(|last| match &last.outcome {
        Outcome::Answered(_) => None,
        Outcome::Unanswered(why) => Some(why.clone()),
    });
    sqlx::query(
        "UPDATE background_jobs SET state = $2, due = $3, holder = $4, lease_until = $5, settled_at = $6, \
         attempts = $7, last_at = $8, last_attempt = $9, last_status = $10, last_why = $11 WHERE id = $1",
    )
    .bind(job.id.as_str())
    .bind(state)
    .bind(due)
    .bind(holder)
    .bind(until)
    .bind(settled)
    .bind(number(job.delivery.attempts))
    .bind(last.map(|last| millis(last.at)))
    .bind(last.map(|last| number(last.attempt)))
    .bind(status)
    .bind(why)
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

fn names(projects: &[ProjectId]) -> Vec<String> {
    projects.iter().map(ToString::to_string).collect()
}

impl PgStores {
    /// Lapses, inside `tx`, the deliveries of `projects` whose lease has run out, skipping any another
    /// transaction holds (it is settling them).
    async fn lapse_due(
        tx: &mut Transaction<'_, Postgres>,
        projects: &[String],
        now: Timestamp,
    ) -> Result<(), BackgroundJobError> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM background_jobs WHERE project = ANY($1) AND state = 'delivering' AND lease_until <= $2 \
             FOR UPDATE SKIP LOCKED"
        ))
        .bind(projects)
        .bind(millis(now))
        .fetch_all(&mut **tx)
        .await
        .map_err(unavailable)?;
        for mut job in readable(&rows, read_job) {
            if job.delivery.lapse(now) {
                write(tx, &job).await?;
            }
        }
        Ok(())
    }
}

impl BackgroundJobStore for PgStores {
    async fn enqueue(&self, job: BackgroundJob, most: u64) -> Result<BackgroundJob, BackgroundJobError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('background_jobs:' || $1, 0))")
            .bind(job.project.as_str())
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM background_jobs WHERE project = $1 AND state IN ('waiting', 'delivering')",
        )
        .bind(job.project.as_str())
        .fetch_one(&mut *tx)
        .await
        .map_err(unavailable)?;
        let waiting = u64::try_from(waiting).unwrap_or(0);
        if waiting >= most {
            tx.rollback().await.map_err(unavailable)?;
            return Err(BackgroundJobError::Full(waiting));
        }
        sqlx::query(
            "INSERT INTO background_jobs (id, team, project, path, payload, created_at, state, attempts, \
             max_attempts) VALUES ($1, $2, $3, $4, $5, $6, 'waiting', 0, $7)",
        )
        .bind(job.id.as_str())
        .bind(job.team.as_str())
        .bind(job.project.as_str())
        .bind(job.path.as_str())
        .bind(&job.payload)
        .bind(millis(job.created_at))
        .bind(number(job.delivery.max_attempts))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        write(&mut tx, &job).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(job)
    }

    async fn claim(
        &self,
        projects: &[ProjectId],
        server: &ServerId,
        now: Timestamp,
        most: usize,
    ) -> Result<Vec<BackgroundJob>, BackgroundJobError> {
        let projects = names(projects);
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        Self::lapse_due(&mut tx, &projects, now).await?;
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM background_jobs WHERE project = ANY($1) AND state = 'waiting' AND due <= $2 \
             ORDER BY due, seq LIMIT $3 FOR UPDATE SKIP LOCKED"
        ))
        .bind(&projects)
        .bind(millis(now))
        .bind(i64::try_from(most).unwrap_or(i64::MAX))
        .fetch_all(&mut *tx)
        .await
        .map_err(unavailable)?;
        let mut claimed = Vec::new();
        for mut job in readable(&rows, read_job) {
            if job.delivery.claim(server, now).is_ok() {
                write(&mut tx, &job).await?;
                claimed.push(job);
            }
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(claimed)
    }

    async fn report(
        &self,
        id: &BackgroundJobId,
        server: &ServerId,
        attempt: u32,
        outcome: Outcome,
        now: Timestamp,
    ) -> Result<BackgroundJob, BackgroundJobError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let row =
            sqlx::query(concat!("SELECT ", columns!(), " FROM background_jobs WHERE id = $1 FOR UPDATE"))
                .bind(id.as_str())
                .fetch_optional(&mut *tx)
                .await
                .map_err(unavailable)?
                .ok_or_else(|| BackgroundJobError::Unknown(id.clone()))?;
        let reported = read_job(&row).and_then(|mut job| {
            job.delivery.report(server, attempt, outcome, now).map_err(|_| BackgroundJobError::NotHeld)?;
            Ok(job)
        });
        let job = match reported {
            Ok(job) => job,
            Err(refused) => {
                // Let go of the row before answering: dropping the transaction only queues its rollback, and a
                // claim straight after this, which skips locked rows, would pass the job by.
                tx.rollback().await.map_err(unavailable)?;
                return Err(refused);
            }
        };
        write(&mut tx, &job).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(job)
    }

    async fn next_due(&self, projects: &[ProjectId]) -> Result<Option<Timestamp>, BackgroundJobError> {
        let next: Option<i64> = sqlx::query_scalar(concat!(
            "SELECT ",
            next_time!(),
            " FROM background_jobs WHERE project = ANY($1) AND ",
            still_open!()
        ))
        .bind(names(projects))
        .fetch_one(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(next.map(timestamp))
    }

    async fn list(&self, project: &ProjectId, most: usize) -> Result<Vec<BackgroundJob>, BackgroundJobError> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM background_jobs WHERE project = $1 ORDER BY seq DESC LIMIT $2"
        ))
        .bind(project.as_str())
        .bind(i64::try_from(most).unwrap_or(i64::MAX))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(&rows, read_job))
    }

    async fn prune(&self, now: Timestamp) -> Result<u64, BackgroundJobError> {
        let ms = |keep: std::time::Duration| i64::try_from(keep.as_millis()).unwrap_or(i64::MAX);
        let done = sqlx::query(
            "DELETE FROM background_jobs WHERE (state = 'done' AND settled_at <= $1 - $2) \
             OR (state = 'dead' AND settled_at <= $1 - $3)",
        )
        .bind(millis(now))
        .bind(ms(KEEP_DONE))
        .bind(ms(KEEP_DEAD))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(done.rows_affected())
    }
}
