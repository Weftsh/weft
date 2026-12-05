//! The moves of apps between servers on Postgres (decision 0071, `specs/tla/Moves.tla`): booking a move and each
//! step of it run under the pool's advisory lock (`crate::pool`), the switch moving the app's placement in the same
//! transaction.

use weft_domain::{
    EnvTarget, Move, MoveCause, MoveEvent, MoveId, MovePhase, ProjectId, ServerId, TeamId, Timestamp,
};
use weft_ports::{MoveStore, ServerStoreError};

use crate::pool::{locked, megabytes};
use crate::servers::unavailable;
use crate::{PgStores, corrupt, millis, timestamp};

/// The phases of a move in flight, as a condition every query builds with `concat!`.
macro_rules! in_flight {
    () => {
        "phase IN ('booked', 'staged', 'switched', 'started')"
    };
}
pub(crate) use in_flight;

/// The phases of a move not yet running on its target (`MovePhase::under_way`).
macro_rules! under_way {
    () => {
        "phase IN ('booked', 'staged', 'switched')"
    };
}

/// The columns a move is read from, in `MoveRow`'s order.
macro_rules! move_columns {
    () => {
        "id, team, project, environment, from_server, to_server, memory_mb, phase, cause, booked_at, changed_at, \
         names_at, why"
    };
}

type MoveRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    i64,
    String,
    String,
    i64,
    i64,
    Option<i64>,
    Option<String>,
);

fn read(
    (id, team, project, environment, from, to, memory_mb, phase, cause, booked_at, changed_at, names_at, why): MoveRow,
) -> Result<Move, ServerStoreError> {
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("moves", e));
    Ok(Move {
        id: MoveId::parse(&id).map_err(|e| bad(&e))?,
        team: TeamId::parse(&team).map_err(|e| bad(&e))?,
        project: ProjectId::parse(&project).map_err(|e| bad(&e))?,
        environment: EnvTarget::ALL
            .into_iter()
            .find(|target| target.as_str() == environment)
            .ok_or_else(|| bad(&format!("no environment {environment}")))?,
        from: ServerId::parse(&from).map_err(|e| bad(&e))?,
        to: ServerId::parse(&to).map_err(|e| bad(&e))?,
        memory_mb: u64::try_from(memory_mb).map_err(|e| bad(&e))?,
        phase: MovePhase::parse(&phase).ok_or_else(|| bad(&format!("phase {phase}")))?,
        cause: MoveCause::parse(&cause).ok_or_else(|| bad(&format!("cause {cause}")))?,
        booked_at: timestamp(booked_at),
        changed_at: timestamp(changed_at),
        names_at: names_at.map(timestamp),
        why,
    })
}

type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

async fn exists(
    tx: &mut Tx,
    query: sqlx::query::QueryScalar<'_, sqlx::Postgres, bool, sqlx::postgres::PgArguments>,
) -> Result<bool, ServerStoreError> {
    query.fetch_one(&mut **tx).await.map_err(unavailable)
}

/// Whether `booking` may be booked, read under the pool's lock.
async fn may_book(tx: &mut Tx, booking: &Move) -> Result<bool, ServerStoreError> {
    let placed_there = exists(
        tx,
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM placements WHERE project = $1 AND environment = $2 AND server = $3)",
        )
        .bind(booking.project.as_str())
        .bind(booking.environment.as_str())
        .bind(booking.from.as_str()),
    )
    .await?;
    let target_takes_it = exists(
        tx,
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM servers WHERE id = $1 AND standing = 'active' AND team = $2)",
        )
        .bind(booking.to.as_str())
        .bind(booking.team.as_str()),
    )
    .await?;
    let in_the_way = exists(
        tx,
        sqlx::query_scalar(concat!(
            "SELECT EXISTS (SELECT 1 FROM moves WHERE (",
            in_flight!(),
            " AND project = $1 AND environment = $2) OR (",
            under_way!(),
            " AND (from_server IN ($3, $4) OR to_server IN ($3, $4))))"
        ))
        .bind(booking.project.as_str())
        .bind(booking.environment.as_str())
        .bind(booking.from.as_str())
        .bind(booking.to.as_str()),
    )
    .await?;
    Ok(placed_there && target_takes_it && !in_the_way)
}

/// Moves the app of `moving` to its target, only while it is still placed on the server it leaves.
async fn switch_placement(tx: &mut Tx, moving: &Move, now: Timestamp) -> Result<bool, ServerStoreError> {
    let done = sqlx::query(
        "UPDATE placements SET server = $4, placed_at = $5 WHERE project = $1 AND environment = $2 AND server = $3",
    )
    .bind(moving.project.as_str())
    .bind(moving.environment.as_str())
    .bind(moving.from.as_str())
    .bind(moving.to.as_str())
    .bind(millis(now))
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(done.rows_affected() == 1)
}

impl MoveStore for PgStores {
    async fn book(&self, booking: Move) -> Result<bool, ServerStoreError> {
        let mut tx = locked(self).await?;
        if !may_book(&mut tx, &booking).await? {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(false);
        }
        let done = sqlx::query(concat!(
            "INSERT INTO moves (",
            move_columns!(),
            ") VALUES ($1, $2, $3, $4, $5, $6, $7, 'booked', $8, $9, $10, $11, $12) ON CONFLICT (id) DO NOTHING"
        ))
        .bind(booking.id.as_str())
        .bind(booking.team.as_str())
        .bind(booking.project.as_str())
        .bind(booking.environment.as_str())
        .bind(booking.from.as_str())
        .bind(booking.to.as_str())
        .bind(megabytes(booking.memory_mb))
        .bind(booking.cause.as_str())
        .bind(millis(booking.booked_at))
        .bind(millis(booking.changed_at))
        .bind(booking.names_at.map(millis))
        .bind(&booking.why)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(done.rows_affected() == 1)
    }

    async fn advance(
        &self,
        id: &MoveId,
        event: MoveEvent,
        now: Timestamp,
        why: Option<&str>,
    ) -> Result<bool, ServerStoreError> {
        let mut tx = locked(self).await?;
        let row: Option<MoveRow> =
            sqlx::query_as(concat!("SELECT ", move_columns!(), " FROM moves WHERE id = $1"))
                .bind(id.as_str())
                .fetch_optional(&mut *tx)
                .await
                .map_err(unavailable)?;
        let moving = row.map(read).transpose()?;
        let next = moving.as_ref().and_then(|m| m.phase.after(event)).filter(|_| event != MoveEvent::Book);
        let (Some(moving), Some(next)) = (moving, next) else {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(false);
        };
        if event == MoveEvent::Switch && !switch_placement(&mut tx, &moving, now).await? {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(false);
        }
        let why = if event == MoveEvent::Cancel { why } else { moving.why.as_deref() };
        sqlx::query("UPDATE moves SET phase = $2, changed_at = $3, why = $4 WHERE id = $1")
            .bind(id.as_str())
            .bind(next.as_str())
            .bind(millis(now))
            .bind(why)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(true)
    }

    async fn names_moved(&self, id: &MoveId, at: Timestamp) -> Result<bool, ServerStoreError> {
        let done = sqlx::query("UPDATE moves SET names_at = $2 WHERE id = $1 AND names_at IS NULL")
            .bind(id.as_str())
            .bind(millis(at))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(done.rows_affected() == 1)
    }

    async fn moving(&self) -> Result<Vec<Move>, ServerStoreError> {
        let rows: Vec<MoveRow> = sqlx::query_as(concat!(
            "SELECT ",
            move_columns!(),
            " FROM moves WHERE ",
            in_flight!(),
            " ORDER BY booked_at, id"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter().map(read).collect()
    }

    async fn find_move(&self, id: &MoveId) -> Result<Option<Move>, ServerStoreError> {
        let row: Option<MoveRow> =
            sqlx::query_as(concat!("SELECT ", move_columns!(), " FROM moves WHERE id = $1"))
                .bind(id.as_str())
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        row.map(read).transpose()
    }

    async fn last_move_off(&self, server: &ServerId) -> Result<Option<Move>, ServerStoreError> {
        let row: Option<MoveRow> = sqlx::query_as(concat!(
            "SELECT ",
            move_columns!(),
            " FROM moves WHERE from_server = $1 ORDER BY booked_at DESC, id DESC LIMIT 1"
        ))
        .bind(server.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.map(read).transpose()
    }
}
