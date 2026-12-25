//! Whether Weft's own lines may be taken from a server: the consent to send something off a customer's server. `switch`
//! is the only statement that writes it. Both statements leave out retired servers themselves, so no way of retiring one
//! has to switch it off, and none can forget to. Nothing else reads it, so neither takes the pool's lock.

use std::collections::BTreeSet;

use weft_domain::{ServerId, TeamId};
use weft_ports::ServerStoreError;

use crate::servers::unavailable;
use crate::{PgStores, corrupt, readable};

pub(crate) async fn switch(
    stores: &PgStores,
    team: &TeamId,
    server: &ServerId,
    on: bool,
) -> Result<bool, ServerStoreError> {
    let changed = sqlx::query(
        "UPDATE servers SET sends_lines = $3 WHERE id = $1 AND team = $2 AND standing <> 'retired'",
    )
    .bind(server.as_str())
    .bind(team.as_str())
    .bind(on)
    .execute(&stores.pool)
    .await
    .map_err(unavailable)?;
    Ok(changed.rows_affected() > 0)
}

pub(crate) async fn on(stores: &PgStores, team: &TeamId) -> Result<BTreeSet<ServerId>, ServerStoreError> {
    let rows: Vec<(String,)> =
        sqlx::query_as("SELECT id FROM servers WHERE team = $1 AND sends_lines AND standing <> 'retired'")
            .bind(team.as_str())
            .fetch_all(&stores.pool)
            .await
            .map_err(unavailable)?;
    let read = readable(rows, |(id,)| ServerId::parse(&id).map_err(|e| corrupt("servers", e)));
    Ok(read.into_iter().collect())
}

#[cfg(test)]
#[path = "server_lines_tests.rs"]
mod tests;
