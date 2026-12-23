//! A team's moves, each read in one query of its rows alone: those a server's routing table needs (decision 0162), and
//! the newest of each app (decision 0246).

use weft_domain::{EnvTarget, Move, ProjectId, ServerId, TeamId};
use weft_ports::ServerStoreError;

use super::{MoveRow, read};
use crate::servers::unavailable;
use crate::{PgStores, readable};

pub(super) async fn moving_in(stores: &PgStores, team: &TeamId) -> Result<Vec<Move>, ServerStoreError> {
    let rows: Vec<MoveRow> = sqlx::query_as(concat!(
        "SELECT ",
        move_columns!(),
        " FROM moves WHERE team = $1 AND ",
        in_flight!(),
        " ORDER BY booked_at, id"
    ))
    .bind(team.as_str())
    .fetch_all(&stores.pool)
    .await
    .map_err(unavailable)?;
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
