//! The moves of apps between servers on Postgres (decision 0071, `specs/tla/Moves.tla`): booking a move and each
//! step of it run under the pool's advisory lock (`crate::pool`), the switch moving the app's placement in the same
//! transaction; and a failed server's apps placed elsewhere under the same lock (decision 0177), a serving spread of
//! the app on the server it lands on becoming its home in the same transaction (decision 0178). The steps themselves
//! are in `steps`.

use weft_domain::{
    EnvTarget, Move, MoveCause, MoveEvent, MoveId, MovePhase, Placement, ProjectId, ServerId, TeamId,
    Timestamp,
};
use weft_ports::{MoveStore, PoolStep, ServerStoreError};

use crate::servers::unavailable;
use crate::tells_of_the_pool::untold;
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
         names_at, why"
    };
}

#[path = "moves_of_team.rs"]
mod of_team;
#[path = "moves_steps.rs"]
pub(crate) mod steps;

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

impl MoveStore for PgStores {
    async fn book(&self, booking: Move) -> Result<bool, ServerStoreError> {
        Ok(untold(self, PoolStep::Book(&booking)).await?.is_some())
    }

    async fn advance(
        &self,
        id: &MoveId,
        event: MoveEvent,
        now: Timestamp,
        why: Option<&str>,
    ) -> Result<bool, ServerStoreError> {
        let step = match event {
            MoveEvent::Cancel => PoolStep::Cancel { id, now, why, undrain: None },
            event => PoolStep::Advance { id, event, now },
        };
        Ok(untold(self, step).await?.is_some())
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
        cutoff: Timestamp,
        now: Timestamp,
        why: &str,
    ) -> Result<bool, ServerStoreError> {
        Ok(untold(self, PoolStep::FailOver { app, to, cutoff, now, why }).await?.is_some())
    }
}
