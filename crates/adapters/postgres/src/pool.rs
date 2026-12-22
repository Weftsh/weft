//! The pool's compare-and-sets on Postgres (`specs/tla/Placement.tla`, `specs/tla/Autoscaler.tla`,
//! `specs/tla/Moves.tla`, `specs/tla/Spreads.tla`): placing an app, a server's standing changing (a drain ending its
//! spreads), a server retiring, booking or advancing a move (`crate::moves`) and each change to a spread
//! (`crate::spreads`) run in a transaction that holds one advisory lock, so none of them reads what another is
//! half-way through changing.

use weft_domain::{EnvTarget, Placement, ProjectId, ServerId, Standing, TeamId, Timestamp};
use weft_ports::ServerStoreError;

use crate::servers::unavailable;
use crate::{PgStores, corrupt, millis, readable, timestamp};

/// Held by every change to placements and standings, for the length of its transaction.
const POOL: i64 = 0x7765_6674_706c_6163;

/// The columns a placement is read from.
macro_rules! placement_columns {
    () => {
        "project, environment, server, memory_mb, placed_at"
    };
}

type PlacementRow = (String, String, String, i64, i64);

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

pub(crate) type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

pub(crate) async fn locked(stores: &PgStores) -> Result<Tx, ServerStoreError> {
    let mut tx = stores.pool.begin().await.map_err(unavailable)?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(POOL)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
    Ok(tx)
}

async fn standing_of(tx: &mut Tx, server: &ServerId) -> Result<Option<Standing>, ServerStoreError> {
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

pub(crate) async fn place(
    stores: &PgStores,
    placement: Placement,
) -> Result<Option<Placement>, ServerStoreError> {
    let mut tx = locked(stores).await?;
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
    if standing_of(&mut tx, &placement.server).await?.is_some_and(|s| s != Standing::Active) {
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

/// `server` stands `to`, if it stood `from`, in a transaction that holds the pool's lock.
pub(crate) async fn stand(
    tx: &mut Tx,
    server: &ServerId,
    from: Standing,
    to: Standing,
    keep_one_active: bool,
) -> Result<bool, ServerStoreError> {
    let (others,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM servers WHERE standing = 'active' AND id <> $1 \
             AND team = (SELECT team FROM servers WHERE id = $1)",
    )
    .bind(server.as_str())
    .fetch_one(&mut **tx)
    .await
    .map_err(unavailable)?;
    if standing_of(tx, server).await? != Some(from) || (keep_one_active && others == 0) {
        return Ok(false);
    }
    sqlx::query("UPDATE servers SET standing = $2 WHERE id = $1")
        .bind(server.as_str())
        .bind(to.as_str())
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    if from == Standing::Active && to == Standing::Draining {
        crate::spreads::drain(tx, server).await?;
    }
    Ok(true)
}

/// Holds `server`'s row until the transaction ends. An agent's call writes it without the pool's lock: held, a call
/// lands wholly before what is read next of who is quiet, or after what that decides (`FailOver` in
/// specs/tla/ServerFailover.tla).
pub(crate) async fn hold_row(tx: &mut Tx, server: &ServerId) -> Result<(), ServerStoreError> {
    sqlx::query("SELECT 1 FROM servers WHERE id = $1 FOR UPDATE")
        .bind(server.as_str())
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    Ok(())
}

/// What a server said of itself, which is nobody's once it is removed: its hosts and its patch state would otherwise
/// stay for good, and an autoscaler removes servers daily. Its apps' states go with its word on them. Each is given the
/// server and its team. A word on its way as its server is removed may be kept yet: one row, which nobody is shown.
const SAID: &[&str] = &[
    "DELETE FROM app_state_words WHERE server = $1 AND team = $2",
    "DELETE FROM server_hygiene WHERE server = $1 AND team = $2",
];

/// Retires `server`, if it drains and no app is placed, spread or moving there, in a transaction that holds the pool's
/// lock.
pub(crate) async fn retire(tx: &mut Tx, server: &ServerId) -> Result<bool, ServerStoreError> {
    let (hosting,): (bool,) = sqlx::query_as(concat!(
        "SELECT EXISTS (SELECT 1 FROM placements WHERE server = $1) \
         OR EXISTS (SELECT 1 FROM spreads WHERE server = $1) OR EXISTS (SELECT 1 FROM moves WHERE ",
        crate::moves::in_flight!(),
        " AND (from_server = $1 OR to_server = $1))"
    ))
    .bind(server.as_str())
    .fetch_one(&mut **tx)
    .await
    .map_err(unavailable)?;
    if hosting || standing_of(tx, server).await? != Some(Standing::Draining) {
        return Ok(false);
    }
    let team: String =
        sqlx::query_scalar("UPDATE servers SET standing = 'retired' WHERE id = $1 RETURNING team")
            .bind(server.as_str())
            .fetch_one(&mut **tx)
            .await
            .map_err(unavailable)?;
    for forget in SAID {
        sqlx::query(*forget)
            .bind(server.as_str())
            .bind(&team)
            .execute(&mut **tx)
            .await
            .map_err(unavailable)?;
    }
    Ok(true)
}

/// Gives up on `server`, whose agent never called in, by a record that says it is retired. One insert-if-absent: an
/// agent's first call (`seen`, an upsert on the same key) and this cannot both make the record; whichever comes second
/// finds it there.
pub(crate) async fn bury(
    tx: &mut Tx,
    server: &ServerId,
    team: &TeamId,
    now: Timestamp,
) -> Result<bool, ServerStoreError> {
    let done = sqlx::query(
        "INSERT INTO servers (id, team, agent_version, first_seen, last_seen, standing) \
         VALUES ($1, $3, '', $2, 0, 'retired') ON CONFLICT (id) DO NOTHING",
    )
    .bind(server.as_str())
    .bind(millis(now))
    .bind(team.as_str())
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(done.rows_affected() == 1)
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

#[cfg(test)]
#[path = "pool_tests.rs"]
mod tests;
