//! Whether Weft's own lines may be taken from a server: the consent to send something off a customer's server. `switch`
//! is the only statement that writes it. Both statements leave out retired servers themselves, so no way of retiring one
//! has to switch it off, and none can forget to. No placement reads it, so neither takes the pool's lock. The list of a
//! team's servers reads it beside the rest (`crate::server_list`), by the same `sending_lines!`.

use std::collections::BTreeSet;

use weft_domain::{ServerId, TeamId};
use weft_ports::ServerStoreError;

use crate::servers::unavailable;
use crate::{PgStores, corrupt, readable};

/// Which servers of the team `$team` are on, where `$retired` is the word for one that is retired: what follows `WHERE`.
macro_rules! sending_lines {
    ($team:literal, $retired:literal) => {
        concat!("team = ", $team, " AND sends_lines AND standing <> ", $retired)
    };
}
pub(crate) use sending_lines;

/// The servers of a team that send their lines.
pub(crate) const ON: &str = concat!("SELECT id FROM servers WHERE ", sending_lines!("$1", "'retired'"));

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
        sqlx::query_as(ON).bind(team.as_str()).fetch_all(&stores.pool).await.map_err(unavailable)?;
    Ok(readable(rows, id).into_iter().collect())
}

pub(crate) fn id((id,): (String,)) -> Result<ServerId, ServerStoreError> {
    ServerId::parse(&id).map_err(|e| unavailable(corrupt("servers", e)))
}

#[cfg(test)]
#[path = "server_lines_tests.rs"]
mod tests;
