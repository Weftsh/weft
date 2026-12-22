//! The moves a server's routing table needs (decision 0162), each read in one query of its team's rows alone.

use weft_domain::{EnvTarget, Move, ProjectId, ServerId, TeamId};
use weft_ports::ServerStoreError;

use super::{MoveRow, read};
use crate::PgStores;
use crate::servers::unavailable;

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
    rows.into_iter().map(read).collect()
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
    rows.into_iter().map(read).collect()
}
