//! Uptime checks on Postgres (decision 0055): a minute is claimed by inserting its row. A check that changes nothing is
//! kept in one statement (`uptime_unchanged.rs`); any other moves the project's standing, and tells its team, in a
//! transaction that holds an advisory lock on the project, for a first check has no row to lock, and then the standing's
//! row, so two control planes recording at once take turns (`specs/tla/Uptime.tla`'s compare-and-set).

use sqlx::{Postgres, Transaction};
use weft_domain::{
    Check, Found, KEPT_OUTAGES, KEPT_UPTIME_CHECKS, Outage, ProjectId, Timestamp, UptimeChange,
    UptimeStanding, UptimeStatus,
};
use weft_ports::{Recorded, TellsOfUptime, UptimeRecord, UptimeStore, UptimeStoreError, Word};

use crate::gathered::{gathered, rows};
use crate::{PgStores, uptime_unchanged};

pub(crate) fn unavailable(error: impl std::fmt::Display) -> UptimeStoreError {
    UptimeStoreError::Unavailable(error.to_string())
}

pub(crate) fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn time(value: i64) -> Timestamp {
    Timestamp::from_millis(unsigned(value))
}

type CheckRow = (i64, i64, Option<i32>, Option<String>, i64);

fn check((minute, at, status, why, took_ms): CheckRow) -> Check {
    let took_ms = unsigned(took_ms);
    let found = match status {
        Some(status) => Found::Answered { status: u16::try_from(status).unwrap_or(u16::MAX), took_ms },
        None => Found::Failed { why: why.unwrap_or_default(), took_ms },
    };
    Check { minute: unsigned(minute), at: time(at), found }
}

/// The columns a standing is read from, in `StandingRow`'s order.
macro_rules! standing_columns {
    () => {
        "down, since, fails, failing_since, last_minute, ever_healthy"
    };
}

type StandingRow = (bool, i64, i32, Option<i64>, i64, bool);

fn standing((down, since, fails, failing_since, last_minute, ever_healthy): StandingRow) -> UptimeStanding {
    UptimeStanding {
        status: if down { UptimeStatus::Down } else { UptimeStatus::Up },
        since: time(since),
        fails: u32::try_from(fails).unwrap_or(0),
        failing_since: failing_since.map(time),
        last_minute: unsigned(last_minute),
        ever_healthy,
    }
}

/// The status it was answered with, or why it was not.
pub(crate) fn answer(found: &Found) -> (Option<i32>, Option<&str>) {
    match found {
        Found::Answered { status, .. } => (Some(i32::from(*status)), None),
        Found::Failed { why, .. } => (None, Some(why.as_str())),
    }
}

async fn keep(
    tx: &mut Transaction<'_, Postgres>,
    project: &ProjectId,
    check: &Check,
) -> Result<(), UptimeStoreError> {
    let (status, why) = answer(&check.found);
    sqlx::query(
        "INSERT INTO uptime_checks (project, minute, at, status, why, took_ms) VALUES ($1, $2, $3, $4, $5, $6) \
         ON CONFLICT (project, minute) DO UPDATE SET at = EXCLUDED.at, status = EXCLUDED.status, \
         why = EXCLUDED.why, took_ms = EXCLUDED.took_ms WHERE uptime_checks.at IS NULL",
    )
    .bind(project.as_str())
    .bind(signed(check.minute))
    .bind(signed(check.at.as_millis()))
    .bind(status)
    .bind(why)
    .bind(signed(check.found.took_ms()))
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

async fn stand(
    tx: &mut Transaction<'_, Postgres>,
    project: &ProjectId,
    next: &UptimeStanding,
) -> Result<(), UptimeStoreError> {
    sqlx::query(
        "INSERT INTO uptime_standing (project, down, since, fails, failing_since, last_minute, ever_healthy) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (project) DO UPDATE SET down = EXCLUDED.down, \
         since = EXCLUDED.since, fails = EXCLUDED.fails, failing_since = EXCLUDED.failing_since, \
         last_minute = EXCLUDED.last_minute, ever_healthy = EXCLUDED.ever_healthy",
    )
    .bind(project.as_str())
    .bind(next.status == UptimeStatus::Down)
    .bind(signed(next.since.as_millis()))
    .bind(i32::try_from(next.fails).unwrap_or(i32::MAX))
    .bind(next.failing_since.map(|at| signed(at.as_millis())))
    .bind(signed(next.last_minute))
    .bind(next.ever_healthy)
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

/// Opens an outage as production goes down, or closes the open one as it comes back.
async fn mark(
    tx: &mut Transaction<'_, Postgres>,
    project: &ProjectId,
    change: &UptimeChange,
) -> Result<(), UptimeStoreError> {
    let query = match change {
        UptimeChange::Down { since, reason, .. } => {
            sqlx::query("INSERT INTO uptime_outages (project, started, reason) VALUES ($1, $2, $3)")
                .bind(project.as_str())
                .bind(signed(since.as_millis()))
                .bind(reason.as_str())
        }
        UptimeChange::Up { at, .. } => {
            sqlx::query("UPDATE uptime_outages SET ended = $2 WHERE project = $1 AND ended IS NULL")
                .bind(project.as_str())
                .bind(signed(at.as_millis()))
        }
    };
    query.execute(&mut **tx).await.map_err(unavailable)?;
    Ok(())
}

async fn forget(
    tx: &mut Transaction<'_, Postgres>,
    project: &ProjectId,
    now: Timestamp,
) -> Result<(), UptimeStoreError> {
    sqlx::query("DELETE FROM uptime_checks WHERE project = $1 AND minute < $2")
        .bind(project.as_str())
        .bind(signed(now.minus(KEPT_UPTIME_CHECKS).as_millis()))
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    sqlx::query("DELETE FROM uptime_outages WHERE project = $1 AND ended < $2")
        .bind(project.as_str())
        .bind(signed(now.minus(KEPT_OUTAGES).as_millis()))
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    Ok(())
}

/// The project's standing, whose row stays as it is read until `tx` ends: the one statement of `uptime_unchanged.rs`
/// waits there. Read before any check is written, which is the order that statement and a project's deletion take.
async fn hold_standing(
    tx: &mut Transaction<'_, Postgres>,
    project: &ProjectId,
) -> Result<Option<UptimeStanding>, UptimeStoreError> {
    let row: Option<StandingRow> = sqlx::query_as(concat!(
        "SELECT ",
        standing_columns!(),
        " FROM uptime_standing WHERE project = $1 FOR UPDATE"
    ))
    .bind(project.as_str())
    .fetch_optional(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(row.map(standing))
}

/// What is kept of the uptime of the project `$1`, its checks from minute `$2` on, in one statement (decision 0265,
/// `crate::gathered`).
const RECORD: &str = concat!(
    "SELECT ",
    gathered!(standing_columns!(), "uptime_standing WHERE project = $1", "project"),
    ", ",
    gathered!(
        "minute, at, status, why, took_ms",
        "uptime_checks WHERE project = $1 AND minute >= $2 AND at IS NOT NULL",
        "minute"
    ),
    ", ",
    gathered!("started, ended, reason", "uptime_outages WHERE project = $1", "started"),
);

/// One text a table, in the order `RECORD` selects them.
type Gathered = (Option<String>, Option<String>, Option<String>);

impl UptimeStore for PgStores {
    async fn claim(&self, project: &ProjectId, minute: u64) -> Result<bool, UptimeStoreError> {
        let claimed = sqlx::query(
            "INSERT INTO uptime_checks (project, minute) VALUES ($1, $2) ON CONFLICT (project, minute) DO NOTHING",
        )
        .bind(project.as_str())
        .bind(signed(minute))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(claimed.rows_affected() == 1)
    }

    async fn read(&self, project: &ProjectId, since: u64) -> Result<UptimeRecord, UptimeStoreError> {
        let (standings, checks, outages): Gathered = sqlx::query_as(RECORD)
            .bind(project.as_str())
            .bind(signed(since))
            .fetch_one(&self.pool)
            .await
            .map_err(unavailable)?;
        let standings: Vec<StandingRow> = rows(standings.as_deref()).map_err(unavailable)?;
        let checks: Vec<CheckRow> = rows(checks.as_deref()).map_err(unavailable)?;
        let outages: Vec<(i64, Option<i64>, String)> = rows(outages.as_deref()).map_err(unavailable)?;
        Ok(UptimeRecord {
            standing: standings.into_iter().next().map(standing),
            checks: checks.into_iter().map(check).collect(),
            outages: outages
                .into_iter()
                .map(|(started, ended, reason)| Outage {
                    started: time(started),
                    ended: ended.map(time),
                    reason,
                })
                .collect(),
        })
    }
}

impl PgStores {
    /// Keeps any check, whatever it changes: a change only with its word in `told`.
    pub(crate) async fn keep_in_transaction(
        &self,
        project: &ProjectId,
        check: &Check,
        told: Option<&(UptimeChange, Word)>,
    ) -> Result<Recorded, UptimeStoreError> {
        let mut lent = self.pool.acquire().await.map_err(unavailable)?;
        let kept = match self.pool.begin_on(&mut lent).await {
            Ok(tx) => keep_all(tx, project, check, told).await,
            Err(error) => Err(unavailable(error)),
        };
        self.pool.give_back(lent, kept.is_ok());
        kept
    }
}

/// What `keep_in_transaction` does in `tx`.
async fn keep_all(
    mut tx: Transaction<'_, Postgres>,
    project: &ProjectId,
    check: &Check,
    told: Option<&(UptimeChange, Word)>,
) -> Result<Recorded, UptimeStoreError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('uptime:' || $1, 0))")
        .bind(project.as_str())
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
    let prior = hold_standing(&mut tx, project).await?;
    keep(&mut tx, project, check).await?;
    let mut change = None;
    if let Some(applied) = UptimeStanding::apply(prior.as_ref(), check) {
        if let Some(made) = &applied.change {
            let Some((_, word)) = told.filter(|(of, _)| of == made) else {
                tx.rollback().await.map_err(unavailable)?;
                let ever_healthy = applied.standing.ever_healthy;
                return Ok(Recorded::Untold { change: made.clone(), ever_healthy });
            };
            mark(&mut tx, project, made).await?;
            crate::tells::say(&mut tx, word).await.map_err(unavailable)?;
        }
        stand(&mut tx, project, &applied.standing).await?;
        change = applied.change;
    }
    forget(&mut tx, project, check.at).await?;
    tx.commit().await.map_err(unavailable)?;
    Ok(Recorded::Kept(change))
}

impl TellsOfUptime<PgStores> for PgStores {
    async fn record(
        &self,
        _: &PgStores,
        project: &ProjectId,
        check: &Check,
        told: Option<&(UptimeChange, Word)>,
    ) -> Result<Recorded, UptimeStoreError> {
        // One that comes with a word was looked at before, and changes something.
        if told.is_none() && uptime_unchanged::keep(&self.pool, project, check).await? {
            return Ok(Recorded::Kept(None));
        }
        self.keep_in_transaction(project, check, told).await
    }
}
