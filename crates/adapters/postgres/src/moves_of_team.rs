//! A team's moves, each read in one query of its rows alone: those a server's routing table needs (decision 0162), and
//! the newest of each app (decision 0246). And one app's moves for memory that were cancelled (decision 0257).

use weft_domain::{EnvTarget, Move, MoveCause, ProjectId, ServerId, TeamId, Timestamp};
use weft_ports::ServerStoreError;

use super::{MoveRow, read};
use crate::servers::unavailable;
use crate::{PgStores, millis, readable};

/// The moves in flight of the team `$1`.
pub(crate) const MOVING: &str = concat!(
    "SELECT ",
    move_columns!(),
    " FROM moves WHERE team = $1 AND ",
    in_flight!(),
    " ORDER BY booked_at, id"
);

pub(super) async fn moving_in(stores: &PgStores, team: &TeamId) -> Result<Vec<Move>, ServerStoreError> {
    let rows: Vec<MoveRow> =
        sqlx::query_as(MOVING).bind(team.as_str()).fetch_all(&stores.pool).await.map_err(unavailable)?;
    Ok(readable(rows, read))
}

pub(super) async fn last_off(
    stores: &PgStores,
    servers: &[ServerId],
    projects: &[ProjectId],
) -> Result<Vec<Move>, ServerStoreError> {
    let from: Vec<&str> = servers.iter().map(ServerId::as_str).collect();
    let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
    let rows: Vec<MoveRow> = sqlx::query_as(concat!(
        "SELECT DISTINCT ON (from_server, project) ",
        move_columns!(),
        " FROM moves WHERE from_server = ANY($1) AND project = ANY($2) AND environment = $3 \
          ORDER BY from_server, project, booked_at DESC, id DESC"
    ))
    .bind(&from)
    .bind(&ids)
    .bind(EnvTarget::Production.as_str())
    .fetch_all(&stores.pool)
    .await
    .map_err(unavailable)?;
    Ok(readable(rows, read))
}

pub(super) async fn last_moves(
    stores: &PgStores,
    projects: &[ProjectId],
) -> Result<Vec<Move>, ServerStoreError> {
    let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
    let rows: Vec<MoveRow> = sqlx::query_as(concat!(
        "SELECT DISTINCT ON (project, environment) ",
        move_columns!(),
        " FROM moves WHERE project = ANY($1) ORDER BY project, environment DESC, booked_at DESC, id DESC"
    ))
    .bind(&ids)
    .fetch_all(&stores.pool)
    .await
    .map_err(unavailable)?;
    Ok(readable(rows, read))
}

/// Found by the index `moves_of_app`: an app has few moves, over or not.
const CANCELLED: &str = concat!(
    "SELECT ",
    move_columns!(),
    " FROM moves WHERE project = $1 AND environment = $2 AND cause = $3 AND phase = 'cancelled' \
     AND changed_at >= $4 ORDER BY changed_at DESC, id DESC"
);

pub(super) async fn cancelled_for_memory(
    stores: &PgStores,
    project: &ProjectId,
    environment: EnvTarget,
    since: Timestamp,
) -> Result<Vec<Move>, ServerStoreError> {
    let rows: Vec<MoveRow> = sqlx::query_as(CANCELLED)
        .bind(project.as_str())
        .bind(environment.as_str())
        .bind(MoveCause::Memory.as_str())
        .bind(millis(since))
        .fetch_all(&stores.pool)
        .await
        .map_err(unavailable)?;
    Ok(readable(rows, read))
}

#[cfg(test)]
#[path = "moves_of_team_tests.rs"]
mod tests;
