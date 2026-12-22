//! `AbuseStore` on Postgres (decision 0089). A report made again is counted on the open one by an upsert on the
//! partial unique index of open reports; the reputation check's takedown is one conditional upsert, so a restore
//! that lands while it runs is never undone (`specs/tla/Takedown.tla`, whose must-fail config reads first). It and a
//! restore are made in one transaction with the word that tells the project's team.

use sqlx::{Postgres, Transaction};
use weft_domain::abuse::{
    NewReport, Report, ReportReason, ReportState, ReportedAddress, Reporter, Takedown, TakenDownBy,
};
use weft_domain::{ProjectId, TeamId, Timestamp};
use weft_ports::{AbuseStore, AbuseStoreError, TellsOfTakedowns, Word};

use crate::{PgStores, corrupt, millis, timestamp};

fn unavailable(error: impl std::fmt::Display) -> AbuseStoreError {
    AbuseStoreError::Unavailable(error.to_string())
}

/// The columns a report is read from, in `ReportRow`'s order.
macro_rules! report_columns {
    () => {
        "id, url, host, project, team, reason, details, contact, reporter, times, first_at, last_at, state"
    };
}

type ReportRow =
    (String, String, String, String, String, String, String, Option<String>, String, i32, i64, i64, String);

fn report(row: ReportRow) -> Result<Report, AbuseStoreError> {
    let (id, url, host, project, team, reason, details, contact, by, times, first_at, last_at, state) = row;
    let bad = |what: &str| unavailable(corrupt("abuse_reports", format!("{what} of {id}")));
    Ok(Report {
        project: ProjectId::parse(&project).map_err(|_| bad("project"))?,
        team: TeamId::parse(&team).map_err(|_| bad("team"))?,
        reason: ReportReason::parse(&reason).ok_or_else(|| bad("reason"))?,
        by: Reporter::parse(&by).ok_or_else(|| bad("reporter"))?,
        state: ReportState::parse(&state).ok_or_else(|| bad("state"))?,
        times: u32::try_from(times).map_err(|_| bad("times"))?,
        address: ReportedAddress { url, host },
        id,
        details,
        contact,
        first_at: timestamp(first_at),
        last_at: timestamp(last_at),
    })
}

fn takedown(row: (String, String, String, i64)) -> Result<Takedown, AbuseStoreError> {
    let (project, by, reason, at) = row;
    let bad = |what: &str| unavailable(corrupt("takedowns", format!("{what} of {project}")));
    Ok(Takedown {
        project: ProjectId::parse(&project).map_err(|_| bad("project"))?,
        by: TakenDownBy::parse(&by).ok_or_else(|| bad("taken_by"))?,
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
        let row: ReportRow = sqlx::query_as(concat!(
            "INSERT INTO abuse_reports (",
            report_columns!(),
            ") VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 1, $10, $10, 'open') ",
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
        .bind(&report.details)
        .bind(report.contact.as_deref())
        .bind(report.by.as_str())
        .bind(millis(at))
        .fetch_one(&self.pool)
        .await
        .map_err(unavailable)?;
        self::report(row)
    }

    async fn open_reports(&self) -> Result<Vec<Report>, AbuseStoreError> {
        let rows: Vec<ReportRow> = sqlx::query_as(concat!(
            "SELECT ",
            report_columns!(),
            " FROM abuse_reports WHERE state = 'open' ORDER BY last_at DESC, id DESC"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter().map(report).collect()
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

    async fn take_down(&self, takedown: &Takedown) -> Result<(), AbuseStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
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
        tx.commit().await.map_err(unavailable)
    }

    async fn taken_down(&self) -> Result<Vec<Takedown>, AbuseStoreError> {
        let rows: Vec<(String, String, String, i64)> = sqlx::query_as(
            "SELECT project, taken_by, reason, taken_at FROM takedowns WHERE down ORDER BY taken_at DESC, project",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter().map(takedown).collect()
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
    async fn take_down_unless_cleared(
        &self,
        _activity: &PgStores,
        takedown: &Takedown,
        word: &Word,
    ) -> Result<bool, AbuseStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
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
