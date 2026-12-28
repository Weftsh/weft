//! What a failover ends of the moves and spreads this release cannot read, such as those a later one left behind when an
//! operator went back. Every list leaves such a row out (`crate::readable`), so no pass has a word for it or takes a
//! step of it, while SQL counts it still: it would hold its app on the failed server, and that server in the pool, for
//! good. Each ends where a readable one would (`FailoverCancel` in `specs/tla/Moves.tla`, `DropDead` and `FailOver` in
//! `specs/tla/Spreads.tla`), with no entry (`specs/tla/StepTold.md`). A move that has switched its app off the failed
//! server ends there too (`FailoverCancelSwitched`): one that reads goes on to its end, and no pass takes this one there.

use weft_domain::{EnvTarget, MovePhase, Placement, ServerId, Timestamp, without_nul};
use weft_ports::ServerStoreError;

use crate::gathered::{gathered, rows};
use crate::moves::{self, MoveRow, ended_by_failure, holds_room, in_flight, move_columns};
use crate::pool::locked;
use crate::servers::unavailable;
use crate::spreads::{self, SpreadRow, spread_columns};
use crate::{PgStores, corrupt, millis};

type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

/// Those of `rows` that `read` refuses.
fn refused<R: Clone, T, E>(rows: Vec<R>, read: impl Fn(R) -> Result<T, E>) -> Vec<R> {
    rows.into_iter().filter(|row| read(row.clone()).is_err()).collect()
}

/// What nobody can read of the moves that hold room and leave or take one of `servers`, of those that have switched off
/// one, and of the spreads on one: read in one statement, as every pass that finds a quiet server asks. One that has
/// switched onto one is left out: the server it left lives, and forwards still for a control plane that reads the move, as
/// one beside this one may during an upgrade. It ends with its app's failover (`end_moves_of`).
async fn unread_by<'c>(
    on: impl sqlx::PgExecutor<'c>,
    servers: &[&str],
) -> Result<(Vec<MoveRow>, Vec<SpreadRow>), ServerStoreError> {
    let (moving, spread): (Option<String>, Option<String>) = sqlx::query_as(concat!(
        "SELECT ",
        gathered!(
            move_columns!(),
            concat!(
                "moves WHERE from_server = ANY($1) AND ",
                in_flight!(),
                " OR to_server = ANY($1) AND ",
                holds_room!()
            ),
            "id"
        ),
        ", ",
        gathered!(spread_columns!(), "spreads WHERE server = ANY($1)", "project")
    ))
    .bind(servers)
    .fetch_one(on)
    .await
    .map_err(unavailable)?;
    let moving = rows::<MoveRow>(moving.as_deref()).map_err(|e| unavailable(corrupt("moves", e)))?;
    let spread = rows::<SpreadRow>(spread.as_deref()).map_err(|e| unavailable(corrupt("spreads", e)))?;
    Ok((refused(moving, moves::read), refused(spread, spreads::read)))
}

/// The servers `end_on` ends this move for: both its ends, or once it has switched the one it left.
fn holds((_, _, _, _, from, to, _, phase, ..): MoveRow) -> impl Iterator<Item = String> {
    let switched = MovePhase::parse(&phase).is_some_and(MovePhase::forwards);
    [Some(from), (!switched).then_some(to)].into_iter().flatten()
}

/// `MoveStore::unread_on`.
pub(crate) async fn unread_on(
    stores: &PgStores,
    servers: &[ServerId],
) -> Result<Vec<ServerId>, ServerStoreError> {
    let ids: Vec<&str> = servers.iter().map(ServerId::as_str).collect();
    let (moves, spreads) = unread_by(&stores.pool, &ids).await?;
    let held: Vec<String> = moves
        .into_iter()
        .flat_map(holds)
        .chain(spreads.into_iter().map(|(_, _, server, ..)| server))
        .collect();
    Ok(servers.iter().filter(|server| held.iter().any(|id| id == server.as_str())).cloned().collect())
}

/// `MoveStore::end_unread`.
pub(crate) async fn end_on(
    stores: &PgStores,
    server: &ServerId,
    cutoff: Timestamp,
    now: Timestamp,
    why: &str,
) -> Result<u32, ServerStoreError> {
    let mut tx = locked(stores).await?;
    match ended_on(&mut tx, server, cutoff, now, why).await {
        Ok(ended) => tx.commit().await.map(|()| ended).map_err(unavailable),
        // Asked for, not left to the drop: the pool's lock is held until it is done.
        Err(error) => {
            tx.rollback().await.map_err(unavailable)?;
            Err(error)
        }
    }
}

/// How many rows `tx` ended: none where the server's agent has called since `cutoff`.
async fn ended_on(
    tx: &mut Tx,
    server: &ServerId,
    cutoff: Timestamp,
    now: Timestamp,
    why: &str,
) -> Result<u32, ServerStoreError> {
    // As `drop_on` does: holding the server's row, an agent's call lands wholly before this read of whether it is quiet,
    // which is judged again on the row as the call left it, or after the rows are ended.
    let quiet = sqlx::query("SELECT 1 FROM servers WHERE id = $1 AND last_seen <= $2 FOR UPDATE")
        .bind(server.as_str())
        .bind(millis(cutoff))
        .fetch_optional(&mut **tx)
        .await
        .map_err(unavailable)?;
    if quiet.is_none() {
        return Ok(0);
    }
    let (moves, spreads) = unread_by(&mut **tx, &[server.as_str()]).await?;
    let moves: Vec<String> = moves.into_iter().map(|(id, ..)| id).collect();
    let spreads: Vec<String> = spreads.into_iter().map(|(_, project, ..)| project).collect();
    cancel(tx, &moves, now, why).await?;
    drop_spreads(tx, &spreads, server).await?;
    Ok(u32::try_from(moves.len() + spreads.len()).unwrap_or(u32::MAX))
}

/// Ends, as cancelled with `why`, each move of `app` that a failover of it meets and nobody can read, in the failover's
/// transaction: one that holds room, and one that had switched it onto the server it leaves.
pub(crate) async fn end_moves_of(
    tx: &mut Tx,
    app: &Placement,
    now: Timestamp,
    why: &str,
) -> Result<(), ServerStoreError> {
    let rows: Vec<MoveRow> = sqlx::query_as(concat!(
        "SELECT ",
        move_columns!(),
        " FROM moves WHERE project = $1 AND environment = $2 AND (",
        holds_room!(),
        " OR to_server = $3 AND ",
        ended_by_failure!(),
        ")"
    ))
    .bind(app.project.as_str())
    .bind(app.environment.as_str())
    .bind(app.server.as_str())
    .fetch_all(&mut **tx)
    .await
    .map_err(unavailable)?;
    let unread: Vec<String> = refused(rows, moves::read).into_iter().map(|(id, ..)| id).collect();
    cancel(tx, &unread, now, why).await
}

/// Ends the spread of `app` on `to`, where it is to start, if nobody can read it, in the failover's transaction: whatever
/// it was, the app's home is there now, and a home holds no spread of its own app. Only a production has spreads.
pub(crate) async fn end_spread_of(
    tx: &mut Tx,
    app: &Placement,
    to: &ServerId,
) -> Result<(), ServerStoreError> {
    if app.environment != EnvTarget::Production {
        return Ok(());
    }
    let there: Option<SpreadRow> = sqlx::query_as(concat!(
        "SELECT ",
        spread_columns!(),
        " FROM spreads WHERE project = $1 AND server = $2"
    ))
    .bind(app.project.as_str())
    .bind(to.as_str())
    .fetch_optional(&mut **tx)
    .await
    .map_err(unavailable)?;
    let there = there.into_iter().collect();
    let unread: Vec<String> =
        refused(there, spreads::read).into_iter().map(|(_, project, ..)| project).collect();
    drop_spreads(tx, &unread, to).await
}

/// Cancels the moves `ids`: the pool's lock is held, so each stands in the phase it was just read in.
async fn cancel(tx: &mut Tx, ids: &[String], now: Timestamp, why: &str) -> Result<(), ServerStoreError> {
    if ids.is_empty() {
        return Ok(());
    }
    sqlx::query("UPDATE moves SET phase = 'cancelled', changed_at = $2, why = $3 WHERE id = ANY($1)")
        .bind(ids)
        .bind(millis(now))
        .bind(without_nul(why))
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    Ok(())
}

/// Drops the spreads of `projects` on `server`, just read under the pool's lock.
async fn drop_spreads(tx: &mut Tx, projects: &[String], server: &ServerId) -> Result<(), ServerStoreError> {
    if projects.is_empty() {
        return Ok(());
    }
    sqlx::query("DELETE FROM spreads WHERE project = ANY($1) AND server = $2")
        .bind(projects)
        .bind(server.as_str())
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    Ok(())
}
