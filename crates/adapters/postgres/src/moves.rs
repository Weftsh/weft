//! The moves of apps between servers on Postgres (decision 0071, `specs/tla/Moves.tla`): booking a move and each
//! step of it run under the pool's advisory lock (`crate::pool`), the switch moving the app's placement in the same
//! transaction; and a failed server's apps placed elsewhere under the same lock (decision 0177), a serving spread of
//! the app on the server it lands on becoming its home in the same transaction (decision 0178).

use weft_domain::autoscale_even::EvenSeen;
use weft_domain::{
    EnvTarget, Move, MoveCause, MoveEvent, MoveId, MovePhase, Placement, ProjectId, ServerId, SpreadPhase,
    TeamId, Timestamp, without_nul,
};
use weft_ports::{MoveStore, ServerStoreError};

use crate::pool::{locked, megabytes};
use crate::room::taken;
use crate::servers::unavailable;
use crate::{PgStores, corrupt, millis, readable, timestamp};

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
pub(crate) use under_way;

/// The phases of a move that holds its target's room (`MovePhase::holds_room`).
macro_rules! holds_room {
    () => {
        "phase IN ('booked', 'staged')"
    };
}
pub(crate) use holds_room;

/// The phases of a move a failure of its target ends (`MoveEvent::Fail` in `weft_domain::moves::TRANSITIONS`): the
/// app is placed on the target from the switch on.
macro_rules! ended_by_failure {
    () => {
        "phase IN ('switched', 'started')"
    };
}

/// The columns a move is read from, in `MoveRow`'s order.
macro_rules! move_columns {
    () => {
        "id, team, project, environment, from_server, to_server, memory_mb, phase, cause, booked_at, changed_at, \
         names_at, led_at, why"
    };
}
pub(crate) use move_columns;

#[path = "moves_booking.rs"]
mod booking;
#[path = "moves_of_team.rs"]
mod of_team;

pub(crate) type MoveRow = (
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
    Option<i64>,
    Option<String>,
);

pub(crate) fn read(
    (
        id,
        team,
        project,
        environment,
        from,
        to,
        memory_mb,
        phase,
        cause,
        booked_at,
        changed_at,
        names_at,
        led_at,
        why,
    ): MoveRow,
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
        led_at: led_at.map(timestamp),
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

/// Places `app` on `to` with `memory_mb` set aside, only while it is still placed on the server it names. Another figure
/// than it had is also that of the deploy with the say, if one has it (`Lands` in `specs/tla/AppMemory.tla`).
async fn place_on(
    tx: &mut Tx,
    app: &Placement,
    to: &ServerId,
    memory_mb: u64,
    now: Timestamp,
) -> Result<bool, ServerStoreError> {
    let done = sqlx::query(
        "UPDATE placements SET server = $4, placed_at = $5, memory_mb = $6, say_memory_mb = \
         CASE WHEN say_deploy IS NOT NULL AND memory_mb <> $6 THEN $6 ELSE say_memory_mb END \
         WHERE project = $1 AND environment = $2 AND server = $3",
    )
    .bind(app.project.as_str())
    .bind(app.environment.as_str())
    .bind(app.server.as_str())
    .bind(to.as_str())
    .bind(millis(now))
    .bind(megabytes(memory_mb))
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(done.rows_affected() == 1)
}

/// Moves the app of `moving` to its target, with what the move held there, only while it is still placed on the server
/// it leaves.
async fn switch_placement(tx: &mut Tx, moving: &Move, now: Timestamp) -> Result<bool, ServerStoreError> {
    let app = Placement {
        project: moving.project.clone(),
        environment: moving.environment,
        server: moving.from.clone(),
        memory_mb: moving.memory_mb,
        placed_at: now,
    };
    place_on(tx, &app, &moving.to, moving.memory_mb, now).await
}

/// Whether `app` may fail over to `to` by `cutoff`, read under the pool's lock: still placed, with the memory it names,
/// on a server that is not retired and whose agent is quiet, `to` active on that server's team, calling, and with room
/// for `memory_mb` beside its placements and the moves booked onto it, and no move of the app holding
/// room: one that has switched it onto the failed server ends with the failover (`end_caught`).
async fn may_fail_over(
    tx: &mut Tx,
    app: &Placement,
    to: &ServerId,
    memory_mb: u64,
    cutoff: Timestamp,
) -> Result<bool, ServerStoreError> {
    exists(
        tx,
        sqlx::query_scalar(concat!(
            "SELECT EXISTS (SELECT 1 FROM placements p JOIN servers f ON f.id = p.server JOIN servers t ON t.id = $4 \
             WHERE p.project = $1 AND p.environment = $2 AND p.server = $3 AND p.memory_mb = $6 \
             AND f.standing <> 'retired' AND f.last_seen <= $5 \
             AND t.standing = 'active' AND t.team = f.team AND t.last_seen > $5 \
             AND (t.memory_mb IS NULL OR $7 + ",
            taken!("$4", " AND NOT (project = $1 AND $2 = 'production')"),
            " <= t.memory_mb) \
             AND NOT EXISTS (SELECT 1 FROM moves WHERE project = $1 AND environment = $2 AND ",
            holds_room!(),
            "))"
        ))
        .bind(app.project.as_str())
        .bind(app.environment.as_str())
        .bind(app.server.as_str())
        .bind(to.as_str())
        .bind(millis(cutoff))
        .bind(megabytes(app.memory_mb))
        .bind(megabytes(memory_mb)),
    )
    .await
}

/// Ends, as cancelled with `why`, any move that had switched `app` onto the server it is failing over from, in the
/// failover's transaction.
async fn end_caught(tx: &mut Tx, app: &Placement, now: Timestamp, why: &str) -> Result<(), ServerStoreError> {
    sqlx::query(concat!(
        "UPDATE moves SET phase = 'cancelled', changed_at = $4, why = $5 \
         WHERE project = $1 AND environment = $2 AND to_server = $3 AND ",
        ended_by_failure!()
    ))
    .bind(app.project.as_str())
    .bind(app.environment.as_str())
    .bind(app.server.as_str())
    .bind(millis(now))
    .bind(why)
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

impl MoveStore for PgStores {
    async fn book(&self, booking: Move) -> Result<bool, ServerStoreError> {
        booking::book(self, booking, None).await
    }

    async fn book_even(&self, booking: Move, seen: &EvenSeen) -> Result<bool, ServerStoreError> {
        booking::book(self, booking, Some(seen)).await
    }

    async fn last_move(
        &self,
        project: &ProjectId,
        environment: EnvTarget,
    ) -> Result<Option<Move>, ServerStoreError> {
        booking::last_move(self, project, environment).await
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
        let next = moving
            .as_ref()
            .and_then(|m| m.phase.after(event))
            .filter(|_| !matches!(event, MoveEvent::Book | MoveEvent::Fail));
        let (Some(moving), Some(next)) = (moving, next) else {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(false);
        };
        if event == MoveEvent::Switch && !switch_placement(&mut tx, &moving, now).await? {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(false);
        }
        let why = if event == MoveEvent::Cancel { why } else { moving.why.as_deref() }.map(without_nul);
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

    async fn lead(&self, id: &MoveId, at: Timestamp) -> Result<bool, ServerStoreError> {
        let done = sqlx::query(
            "UPDATE moves SET led_at = $2 WHERE id = $1 AND led_at IS NULL AND phase IN ('switched', 'started')",
        )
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
        Ok(readable(rows, read))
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

    async fn moves_off(&self, server: &ServerId) -> Result<Vec<Move>, ServerStoreError> {
        let rows: Vec<MoveRow> = sqlx::query_as(concat!(
            "SELECT ",
            move_columns!(),
            " FROM moves WHERE from_server = $1 ORDER BY booked_at DESC, id DESC"
        ))
        .bind(server.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, read))
    }

    async fn moving_in(&self, team: &TeamId) -> Result<Vec<Move>, ServerStoreError> {
        of_team::moving_in(self, team).await
    }

    async fn last_moves(&self, projects: &[ProjectId]) -> Result<Vec<Move>, ServerStoreError> {
        of_team::last_moves(self, projects).await
    }

    async fn last_off(
        &self,
        servers: &[ServerId],
        projects: &[ProjectId],
    ) -> Result<Vec<Move>, ServerStoreError> {
        of_team::last_off(self, servers, projects).await
    }

    async fn fail_over(
        &self,
        app: &Placement,
        to: &ServerId,
        memory_mb: u64,
        cutoff: Timestamp,
        now: Timestamp,
        why: &str,
    ) -> Result<bool, ServerStoreError> {
        let mut tx = locked(self).await?;
        // An agent's call writes its server's row without the pool's lock: holding that row, a call lands wholly
        // before this read of who is quiet or after the app has moved (`FailOver` in specs/tla/ServerFailover.tla).
        sqlx::query("SELECT 1 FROM servers WHERE id = $1 FOR UPDATE")
            .bind(app.server.as_str())
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let spread = crate::spreads::spread_there(&mut tx, &app.project, app.environment, to).await?;
        if spread.is_some_and(|phase| phase != SpreadPhase::Serving)
            || !may_fail_over(&mut tx, app, to, memory_mb, cutoff).await?
            || !place_on(&mut tx, app, to, memory_mb, now).await?
        {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(false);
        }
        if spread.is_some() {
            crate::spreads::promote(&mut tx, &app.project, to).await?;
        }
        end_caught(&mut tx, app, now, why).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(true)
    }
}
