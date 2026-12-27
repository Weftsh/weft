//! The servers made in a cloud for many teams, read in one query.

use weft_domain::{CloudServer, TeamId};
use weft_ports::CloudStoreError;

use super::{ServerRow, cloud_server_columns, server, unavailable};
use crate::{PgStores, readable};

pub(super) async fn servers_of(
    stores: &PgStores,
    teams: &[TeamId],
) -> Result<Vec<CloudServer>, CloudStoreError> {
    let ids: Vec<&str> = teams.iter().map(TeamId::as_str).collect();
    let rows: Vec<ServerRow> = sqlx::query_as(concat!(
        "SELECT ",
        cloud_server_columns!(),
        " FROM cloud_servers WHERE team = ANY($1) ORDER BY team COLLATE \"C\", id"
    ))
    .bind(&ids)
    .fetch_all(&stores.pool)
    .await
    .map_err(unavailable)?;
    Ok(readable(rows, server))
}
