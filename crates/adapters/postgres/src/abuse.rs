//! `AbuseStore` on Postgres (decision 0089). A report made again is counted on the open one by an upsert on the
//! partial unique index of open reports; the reputation check's takedown is one conditional upsert, so a restore
//! that lands while it runs is never undone (`specs/tla/Takedown.tla`, whose must-fail config reads first). It, the
//! operator's takedown and a restore are each made in one transaction with the word that tells the project's team.

use sqlx::postgres::PgRow;
use sqlx::{FromRow, Postgres, Row, Transaction};
use weft_domain::abuse::{
    NewReport, Report, ReportReason, ReportState, ReportedAddress, Reporter, Said, Takedown, TakenDownBy,
};
use weft_domain::{ProjectId, ProjectSlug, TeamId, Timestamp, without_nul};
use weft_ports::{AbuseStore, AbuseStoreError, TellsOfTakedowns, Word};

use crate::{PgStores, corrupt, millis, readable, timestamp};

fn unavailable(error: impl std::fmt::Display) -> AbuseStoreError {
    AbuseStoreError::Unavailable(error.to_string())
}

/// The columns a report is read from, in `ReportRow`'s order.
macro_rules! report_columns {
    () => {
        "id, url, host, project, team, reason, details, contact, reporter, times, first_at, last_at, state, latest"
    };
}

type ReportRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    String,
    i32,
    i64,
    i64,
    String,
    String,
);

/// What a later report said, as `latest` holds it: its address, its words, where to answer and when.
type SaidKept = (String, String, Option<String>, u64);

fn written(latest: &[Said]) -> Result<String, AbuseStoreError> {
    let kept: Vec<SaidKept> = latest
        .iter()
        .map(|said| (said.url.clone(), said.details.clone(), said.contact.clone(), said.at.as_millis()))
        .collect();
    serde_json::to_string(&kept).map_err(unavailable)
}

fn read_latest(text: &str) -> Option<Vec<Said>> {
    let kept: Vec<SaidKept> = serde_json::from_str(text).ok()?;
    let said = |(url, details, contact, at)| Said { url, details, contact, at: Timestamp::from_millis(at) };
    Some(kept.into_iter().map(said).collect())
}

fn report(row: ReportRow) -> Result<Report, AbuseStoreError> {
    let (id, url, host, project, team, reason, details, contact, by, times, first_at, last_at, state, latest) =
        row;
    let bad = |what: &str| unavailable(corrupt("abuse_reports", format!("{what} of {id}")));
    Ok(Report {
        project: ProjectId::parse(&project).map_err(|_| bad("project"))?,
        team: TeamId::parse(&team).map_err(|_| bad("team"))?,
        reason: ReportReason::parse(&reason).ok_or_else(|| bad("reason"))?,
        by: Reporter::parse(&by).ok_or_else(|| bad("reporter"))?,
        state: ReportState::parse(&state).ok_or_else(|| bad("state"))?,
        latest: read_latest(&latest).ok_or_else(|| bad("latest"))?,
        deleted_as: None,
        times: u32::try_from(times).map_err(|_| bad("times"))?,
        address: ReportedAddress { url, host },
        id,
        details,
        contact,
        first_at: timestamp(first_at),
        last_at: timestamp(last_at),
    })
}

/// An open report, and the name of its project when its team has deleted it.
fn open_report(row: &PgRow) -> Result<Report, AbuseStoreError> {
    let mut read = report(ReportRow::from_row(row).map_err(unavailable)?)?;
    let deleted_as: Option<String> = row.try_get("deleted_as").map_err(unavailable)?;
    read.deleted_as = deleted_as
        .map(|name| ProjectSlug::parse(&name))
        .transpose()
        .map_err(|e| unavailable(corrupt("deleted_projects", e)))?;
    Ok(read)
}

/// A project is as down when this release cannot read who took it down, which its operator answers for.
fn takedown(row: (String, String, String, i64)) -> Result<Takedown, AbuseStoreError> {
    let (project, by, reason, at) = row;
    let bad = |what: &str| unavailable(corrupt("takedowns", format!("{what} of {project}")));
    Ok(Takedown {
        project: ProjectId::parse(&project).map_err(|_| bad("project"))?,
        by: TakenDownBy::parse(&by).unwrap_or(TakenDownBy::Operator),
        reason,
        at: timestamp(at),
    })
}

/// Keeps what `tx` changed with `word`, or neither.
async fn told(mut tx: Transaction<'static, Postgres>, word: &Word) -> Result<(), AbuseStoreError> {
    let said = crate::tells::say(&mut tx, word).await;
    match said.is_ok() {
        true => tx.commit().await.map_err(unavailable)?,
        // Asked for, not left to the drop: the project's row is locked until it is done.
        false => tx.rollback().await.map_err(unavailable)?,
    }
    said.map_err(unavailable)
}

impl PgStores {
    /// Holds the project's row, when it is there, as it is taken down: its deletion, which locks the row first, either
    /// finds the takedown and stops, or has ended by the time it is made.
    async fn hold(tx: &mut sqlx::PgConnection, project: &ProjectId) -> Result<(), AbuseStoreError> {
        sqlx::query("SELECT 1 FROM projects WHERE id = $1 FOR KEY SHARE")
            .bind(project.as_str())
            .execute(tx)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    /// Closes a project's open reports as taken down, in the transaction that takes it down.
    async fn close_reports_of(
        tx: &mut sqlx::PgConnection,
        project: &ProjectId,
    ) -> Result<(), AbuseStoreError> {
        sqlx::query("UPDATE abuse_reports SET state = 'taken_down' WHERE project = $1 AND state = 'open'")
            .bind(project.as_str())
            .execute(tx)
            .await
            .map_err(unavailable)?;
        Ok(())
    }
}

impl AbuseStore for PgStores {
    async fn report(&self, report: NewReport, id: &str, at: Timestamp) -> Result<Report, AbuseStoreError> {
        // The upsert locks the report's row to the end of the transaction, so of two reports at once each adds its
        // words to what the other kept.
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let row: ReportRow = sqlx::query_as(concat!(
            "INSERT INTO abuse_reports (",
            report_columns!(),
            ") VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 1, $10, $10, 'open', '[]') ",
            "ON CONFLICT (project, reason) WHERE state = 'open' ",
            "DO UPDATE SET times = abuse_reports.times + 1, last_at = EXCLUDED.last_at RETURNING ",
            report_columns!()
        ))
        .bind(id)
        .bind(&report.address.url)
        .bind(&report.address.host)
        .bind(report.project.as_str())
        .bind(report.team.as_str())
        .bind(report.reason.as_str())
        .bind(without_nul(&report.details))
        .bind(report.contact.as_ref().map(without_nul))
        .bind(report.by.as_str())
        .bind(millis(at))
        .fetch_one(&mut *tx)
        .await
        .map_err(unavailable)?;
        let mut counted = self::report(row)?;
        if counted.id != id {
            let NewReport { address, details, contact, .. } = report;
            counted.keep(Said { url: address.url, details, contact, at });
            sqlx::query("UPDATE abuse_reports SET latest = $2 WHERE id = $1")
                .bind(&counted.id)
                .bind(written(&counted.latest)?)
                .execute(&mut *tx)
                .await
                .map_err(unavailable)?;
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(counted)
    }

    async fn open_reports(&self) -> Result<Vec<Report>, AbuseStoreError> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            report_columns!(),
            ", (SELECT name FROM deleted_projects WHERE deleted_projects.id = abuse_reports.project) AS deleted_as",
            " FROM abuse_reports WHERE state = 'open' ORDER BY last_at DESC, id DESC"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(&rows, open_report))
    }

    async fn dismiss(&self, id: &str) -> Result<bool, AbuseStoreError> {
        let done =
            sqlx::query("UPDATE abuse_reports SET state = 'dismissed' WHERE id = $1 AND state = 'open'")
                .bind(id)
                .execute(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(done.rows_affected() == 1)
    }

    async fn taken_down(&self) -> Result<Vec<Takedown>, AbuseStoreError> {
        let rows: Vec<(String, String, String, i64)> = sqlx::query_as(
            "SELECT project, taken_by, reason, taken_at FROM takedowns WHERE down ORDER BY taken_at DESC, project",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, takedown))
    }

    async fn taken_down_of(&self, projects: &[ProjectId]) -> Result<Vec<Takedown>, AbuseStoreError> {
        let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let rows: Vec<(String, String, String, i64)> = sqlx::query_as(
            "SELECT project, taken_by, reason, taken_at FROM takedowns
             WHERE down AND project = ANY($1) ORDER BY taken_at DESC, project",
        )
        .bind(&ids)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, takedown))
    }

    async fn takedown_of(&self, project: &ProjectId) -> Result<Option<Takedown>, AbuseStoreError> {
        let row: Option<(String, String, String, i64)> = sqlx::query_as(
            "SELECT project, taken_by, reason, taken_at FROM takedowns WHERE project = $1 AND down",
        )
        .bind(project.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.map(takedown).transpose()
    }
}

impl TellsOfTakedowns<PgStores> for PgStores {
    async fn take_down(
        &self,
        _activity: &PgStores,
        takedown: &Takedown,
        word: &Word,
    ) -> Result<(), AbuseStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        Self::hold(&mut tx, &takedown.project).await?;
        sqlx::query(
            "INSERT INTO takedowns (project, down, cleared, taken_by, reason, taken_at) \
             VALUES ($1, true, false, $2, $3, $4) ON CONFLICT (project) DO UPDATE SET down = true, cleared = false, \
             taken_by = EXCLUDED.taken_by, reason = EXCLUDED.reason, taken_at = EXCLUDED.taken_at",
        )
        .bind(takedown.project.as_str())
        .bind(takedown.by.as_str())
        .bind(&takedown.reason)
        .bind(millis(takedown.at))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        Self::close_reports_of(&mut tx, &takedown.project).await?;
        told(tx, word).await
    }

    async fn take_down_unless_cleared(
        &self,
        _activity: &PgStores,
        takedown: &Takedown,
        word: &Word,
    ) -> Result<bool, AbuseStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        Self::hold(&mut tx, &takedown.project).await?;
        // One write: the row a restore changes is locked and its standing judged afresh as it is written.
        let took: Option<(String,)> = sqlx::query_as(
            "INSERT INTO takedowns (project, down, cleared, taken_by, reason, taken_at) \
             VALUES ($1, true, false, $2, $3, $4) ON CONFLICT (project) DO UPDATE SET down = true, \
             taken_by = EXCLUDED.taken_by, reason = EXCLUDED.reason, taken_at = EXCLUDED.taken_at \
             WHERE NOT takedowns.down AND NOT takedowns.cleared RETURNING project",
        )
        .bind(takedown.project.as_str())
        .bind(takedown.by.as_str())
        .bind(&takedown.reason)
        .bind(millis(takedown.at))
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?;
        if took.is_none() {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(false);
        }
        Self::close_reports_of(&mut tx, &takedown.project).await?;
        told(tx, word).await?;
        Ok(true)
    }

    async fn restore(
        &self,
        _activity: &PgStores,
        project: &ProjectId,
        word: &Word,
    ) -> Result<bool, AbuseStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let done =
            sqlx::query("UPDATE takedowns SET down = false, cleared = true WHERE project = $1 AND down")
                .bind(project.as_str())
                .execute(&mut *tx)
                .await
                .map_err(unavailable)?;
        if done.rows_affected() == 0 {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(false);
        }
        told(tx, word).await?;
        Ok(true)
    }
}
