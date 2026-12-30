//! The pool's compare-and-sets on Postgres (`specs/tla/Placement.tla`, `specs/tla/Autoscaler.tla`,
//! `specs/tla/Moves.tla`, `specs/tla/Spreads.tla`): placing an app, a server's standing changing (`crate::stand`) or its
//! labels, a server retiring, booking or advancing a move (`crate::moves`), handing a deploy its memory
//! (`crate::figures`) and each change to a spread (`crate::spreads`) run in a transaction that holds one advisory lock,
//! so none of them reads what another is half-way through changing.

use weft_domain::marketplace::MarketplaceName;
use weft_domain::{EnvTarget, Placement, ProjectId, ServerId, Standing, TeamId};
use weft_ports::ServerStoreError;

use crate::room::has_room;
use crate::servers::unavailable;
use crate::{PgStores, corrupt, millis, readable, timestamp};

/// Held by every change to placements, standings and labels, for the length of its transaction.
const POOL: i64 = 0x7765_6674_706c_6163;

/// Takes it, once whoever has it is done.
pub(crate) const LOCK: &str = "SELECT pg_advisory_xact_lock($1)";

/// The columns a placement is read from.
macro_rules! placement_columns {
    () => {
        "project, environment, server, memory_mb, placed_at"
    };
}
pub(crate) use placement_columns;

pub(crate) type PlacementRow = (String, String, String, i64, i64);

pub(crate) fn placed(
    (project, environment, server, memory_mb, placed_at): PlacementRow,
) -> Result<Placement, ServerStoreError> {
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("placements", e));
    let environment = EnvTarget::ALL
        .into_iter()
        .find(|target| target.as_str() == environment)
        .ok_or_else(|| bad(&format!("no environment {environment}")))?;
    Ok(Placement {
        project: ProjectId::parse(&project).map_err(|e| bad(&e))?,
        environment,
        server: ServerId::parse(&server).map_err(|e| bad(&e))?,
        memory_mb: u64::try_from(memory_mb).map_err(|e| bad(&e))?,
        placed_at: timestamp(placed_at),
    })
}

/// Megabytes as Postgres keeps them; no server has more than `i64::MAX` of them.
pub(crate) fn megabytes(mb: u64) -> i64 {
    i64::try_from(mb).unwrap_or(i64::MAX)
}

pub(crate) async fn locked(
    stores: &PgStores,
) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, ServerStoreError> {
    let mut tx = stores.pool.begin().await.map_err(unavailable)?;
    lock(&mut tx).await?;
    Ok(tx)
}

async fn lock(tx: &mut sqlx::Transaction<'static, sqlx::Postgres>) -> Result<(), ServerStoreError> {
    sqlx::query(LOCK).bind(POOL).execute(&mut **tx).await.map_err(unavailable)?;
    Ok(())
}

/// As `locked`, to write a placement, a move or a spread of `project`: none once the project was deleted (decision
/// 0193). Its row is held before the pool's lock, so nobody waits for that while a deletion runs.
pub(crate) async fn locked_for(
    stores: &PgStores,
    project: &ProjectId,
) -> Result<Option<sqlx::Transaction<'static, sqlx::Postgres>>, ServerStoreError> {
    let mut tx = stores.pool.begin().await.map_err(unavailable)?;
    if !crate::project_deletion::held(&mut tx, project).await.map_err(unavailable)? {
        tx.rollback().await.map_err(unavailable)?;
        return Ok(None);
    }
    lock(&mut tx).await?;
    Ok(Some(tx))
}

pub(crate) async fn standing_of(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    server: &ServerId,
) -> Result<Option<Standing>, ServerStoreError> {
    let row: Option<(String,)> = sqlx::query_as("SELECT standing FROM servers WHERE id = $1")
        .bind(server.as_str())
        .fetch_optional(&mut **tx)
        .await
        .map_err(unavailable)?;
    row.map(|(text,)| {
        Standing::parse(&text).ok_or_else(|| unavailable(corrupt("servers", format!("standing {text}"))))
    })
    .transpose()
}

/// Records `placement` where the app has none, its project was not deleted, its server stands active and, unless
/// `regardless`, has the room.
pub(crate) async fn place(
    stores: &PgStores,
    placement: Placement,
    regardless: bool,
) -> Result<Option<Placement>, ServerStoreError> {
    let Some(mut tx) = locked_for(stores, &placement.project).await? else { return Ok(None) };
    let existing: Option<PlacementRow> = sqlx::query_as(concat!(
        "SELECT ",
        placement_columns!(),
        " FROM placements WHERE project = $1 AND environment = $2"
    ))
    .bind(placement.project.as_str())
    .bind(placement.environment.as_str())
    .fetch_optional(&mut *tx)
    .await
    .map_err(unavailable)?;
    if let Some(row) = existing {
        tx.commit().await.map_err(unavailable)?;
        return placed(row).map(Some);
    }
    let stands = standing_of(&mut tx, &placement.server).await?.is_none_or(|s| s == Standing::Active);
    if !stands || !(regardless || has_room(&mut tx, &placement.server, placement.memory_mb).await?) {
        tx.commit().await.map_err(unavailable)?;
        return Ok(None);
    }
    sqlx::query(
        "INSERT INTO placements (project, environment, server, memory_mb, placed_at) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(placement.project.as_str())
    .bind(placement.environment.as_str())
    .bind(placement.server.as_str())
    .bind(megabytes(placement.memory_mb))
    .bind(millis(placement.placed_at))
    .execute(&mut *tx)
    .await
    .map_err(unavailable)?;
    tx.commit().await.map_err(unavailable)?;
    Ok(Some(placement))
}

/// What a server said of itself, which is nobody's once it is removed: its hosts and its patch state would otherwise
/// stay for good, and an autoscaler removes servers daily. Its apps' states go with its word on them, and the deleted
/// services it had yet to remove with it, as it may never say that it did (`specs/tla/ServiceRuns.tla`). Each is given the
/// server and its team. A word on its way as its server is removed may be kept yet: one row, which nobody is shown.
const SAID: &[&str] = &[
    "DELETE FROM app_state_words WHERE server = $1 AND team = $2",
    "DELETE FROM server_hygiene WHERE server = $1 AND team = $2",
    "DELETE FROM marketplace_gone WHERE server = $1 AND team = $2",
];

pub(crate) async fn retire(stores: &PgStores, server: &ServerId) -> Result<bool, ServerStoreError> {
    let mut tx = locked(stores).await?;
    // Behind a service's deletion under way, which holds the server's row (`crate::marketplace_gone::remember`): what is
    // asked next finds the service gone.
    sqlx::query("SELECT 1 FROM servers WHERE id = $1 FOR NO KEY UPDATE")
        .bind(server.as_str())
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
    let (hosting,): (bool,) = sqlx::query_as(concat!(
        "SELECT EXISTS (SELECT 1 FROM placements WHERE server = $1) \
         OR EXISTS (SELECT 1 FROM spreads WHERE server = $1) \
         OR EXISTS (SELECT 1 FROM marketplace_services WHERE server = $1) OR EXISTS (SELECT 1 FROM moves WHERE ",
        crate::moves::in_flight!(),
        " AND (from_server = $1 OR to_server = $1))"
    ))
    .bind(server.as_str())
    .fetch_one(&mut *tx)
    .await
    .map_err(unavailable)?;
    let allowed = !hosting && standing_of(&mut tx, server).await? == Some(Standing::Draining);
    if allowed {
        let team: String =
            sqlx::query_scalar("UPDATE servers SET standing = 'retired' WHERE id = $1 RETURNING team")
                .bind(server.as_str())
                .fetch_one(&mut *tx)
                .await
                .map_err(unavailable)?;
        for forget in SAID {
            sqlx::query(*forget)
                .bind(server.as_str())
                .bind(&team)
                .execute(&mut *tx)
                .await
                .map_err(unavailable)?;
        }
    }
    tx.commit().await.map_err(unavailable)?;
    Ok(allowed)
}

pub(crate) async fn placements(stores: &PgStores) -> Result<Vec<Placement>, ServerStoreError> {
    let rows: Vec<PlacementRow> = sqlx::query_as(concat!(
        "SELECT ",
        placement_columns!(),
        " FROM placements ORDER BY project, environment"
    ))
    .fetch_all(&stores.pool)
    .await
    .map_err(unavailable)?;
    Ok(readable(rows, placed))
}

pub(crate) async fn placements_of(
    stores: &PgStores,
    projects: &[ProjectId],
) -> Result<Vec<Placement>, ServerStoreError> {
    let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
    let rows: Vec<PlacementRow> = sqlx::query_as(concat!(
        "SELECT ",
        placement_columns!(),
        " FROM placements WHERE project = ANY($1) ORDER BY project, environment"
    ))
    .bind(&ids)
    .fetch_all(&stores.pool)
    .await
    .map_err(unavailable)?;
    Ok(readable(rows, placed))
}

pub(crate) async fn placements_in(
    stores: &PgStores,
    team: &TeamId,
) -> Result<Vec<Placement>, ServerStoreError> {
    let rows: Vec<PlacementRow> = sqlx::query_as(concat!(
        "SELECT ",
        placement_columns!(),
        " FROM placements WHERE server = ANY (SELECT id FROM servers WHERE team = $1) \
          ORDER BY project, environment"
    ))
    .bind(team.as_str())
    .fetch_all(&stores.pool)
    .await
    .map_err(unavailable)?;
    Ok(readable(rows, placed))
}

pub(crate) async fn services_on(
    stores: &PgStores,
    team: &TeamId,
    server: &ServerId,
) -> Result<Vec<MarketplaceName>, ServerStoreError> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT name FROM marketplace_services WHERE team = $1 AND server = $2 ORDER BY name COLLATE \"C\"",
    )
    .bind(team.as_str())
    .bind(server.as_str())
    .fetch_all(&stores.pool)
    .await
    .map_err(unavailable)?;
    let bad = |e| unavailable(corrupt("marketplace_services", e));
    // ast-grep-ignore: list-read-fails-whole -- left out, a server would be said to be free of a service that is on it
    rows.into_iter().map(|(name,)| MarketplaceName::parse(&name).map_err(bad)).collect()
}

#[cfg(test)]
#[path = "pool_tests.rs"]
mod tests;
