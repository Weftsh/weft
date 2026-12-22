//! The steps of a move and a failover on Postgres, each in a transaction that holds the pool's lock (`crate::pool`):
//! `crate::moves` takes one that nobody is told of, `crate::tells_of_the_pool` one with the words that tell of it.

use weft_domain::{Move, MoveEvent, MoveId, Placement, ServerId, SpreadPhase, Timestamp, without_nul};
use weft_ports::ServerStoreError;

use super::{MoveRow, read};
use crate::pool::{Tx, megabytes};
use crate::servers::unavailable;
use crate::{millis, readable};

async fn exists(
    tx: &mut Tx,
    query: sqlx::query::QueryScalar<'_, sqlx::Postgres, bool, sqlx::postgres::PgArguments>,
) -> Result<bool, ServerStoreError> {
    query.fetch_one(&mut **tx).await.map_err(unavailable)
}

/// Whether `booking` may be booked, read under the pool's lock.
async fn may_book(tx: &mut Tx, booking: &Move) -> Result<bool, ServerStoreError> {
    let placed_there = exists(
        tx,
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM placements WHERE project = $1 AND environment = $2 AND server = $3)",
        )
        .bind(booking.project.as_str())
        .bind(booking.environment.as_str())
        .bind(booking.from.as_str()),
    )
    .await?;
    let target_takes_it = exists(
        tx,
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM servers WHERE id = $1 AND standing = 'active' AND team = $2)",
        )
        .bind(booking.to.as_str())
        .bind(booking.team.as_str()),
    )
    .await?;
    let in_the_way = exists(
        tx,
        sqlx::query_scalar(concat!(
            "SELECT EXISTS (SELECT 1 FROM moves WHERE (",
            in_flight!(),
            " AND project = $1 AND environment = $2) OR (",
            under_way!(),
            " AND (from_server IN ($3, $4) OR to_server IN ($3, $4))))"
        ))
        .bind(booking.project.as_str())
        .bind(booking.environment.as_str())
        .bind(booking.from.as_str())
        .bind(booking.to.as_str()),
    )
    .await?;
    let spread_there =
        crate::spreads::spread_there(tx, &booking.project, booking.environment, &booking.to).await?.is_some();
    Ok(placed_there && target_takes_it && !in_the_way && !spread_there)
}

/// Places `app` on `to`, only while it is still placed on the server it names.
async fn place_on(
    tx: &mut Tx,
    app: &Placement,
    to: &ServerId,
    now: Timestamp,
) -> Result<bool, ServerStoreError> {
    let done = sqlx::query(
        "UPDATE placements SET server = $4, placed_at = $5 WHERE project = $1 AND environment = $2 AND server = $3",
    )
    .bind(app.project.as_str())
    .bind(app.environment.as_str())
    .bind(app.server.as_str())
    .bind(to.as_str())
    .bind(millis(now))
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(done.rows_affected() == 1)
}

/// Moves the app of `moving` to its target, only while it is still placed on the server it leaves.
async fn switch_placement(tx: &mut Tx, moving: &Move, now: Timestamp) -> Result<bool, ServerStoreError> {
    let app = Placement {
        project: moving.project.clone(),
        environment: moving.environment,
        server: moving.from.clone(),
        memory_mb: moving.memory_mb,
        placed_at: now,
    };
    place_on(tx, &app, &moving.to, now).await
}

/// Whether `app` may fail over to `to` by `cutoff`, read under the pool's lock: still placed on a server that is not
/// retired and whose agent is quiet, `to` active on that server's team, calling, and with room for the app's
/// memory as the store has it beside its placements and the moves booked onto it, and no move of the app holding
/// room: one that has switched it onto the failed server ends with the failover (`end_caught`).
async fn may_fail_over(
    tx: &mut Tx,
    app: &Placement,
    to: &ServerId,
    cutoff: Timestamp,
) -> Result<bool, ServerStoreError> {
    exists(
        tx,
        sqlx::query_scalar(concat!(
            "SELECT EXISTS (SELECT 1 FROM placements p JOIN servers f ON f.id = p.server JOIN servers t ON t.id = $4 \
             WHERE p.project = $1 AND p.environment = $2 AND p.server = $3 \
             AND f.standing <> 'retired' AND f.last_seen <= $5 \
             AND t.standing = 'active' AND t.team = f.team AND t.last_seen > $5 \
             AND (t.memory_mb IS NULL OR p.memory_mb \
                  + (SELECT COALESCE(SUM(memory_mb), 0) FROM placements WHERE server = $4) \
                  + (SELECT COALESCE(SUM(memory_mb), 0) FROM moves WHERE to_server = $4 AND ",
            holds_room!(),
            ") + (SELECT COALESCE(SUM(memory_mb), 0) FROM spreads WHERE server = $4 \
                     AND NOT (project = $1 AND $2 = 'production')) <= t.memory_mb) \
             AND NOT EXISTS (SELECT 1 FROM moves WHERE project = $1 AND environment = $2 AND ",
            holds_room!(),
            "))"
        ))
        .bind(app.project.as_str())
        .bind(app.environment.as_str())
        .bind(app.server.as_str())
        .bind(to.as_str())
        .bind(millis(cutoff)),
    )
    .await
}

/// Books `booking`, if it may be.
pub(crate) async fn book(tx: &mut Tx, booking: &Move) -> Result<bool, ServerStoreError> {
    if !may_book(tx, booking).await? {
        return Ok(false);
    }
    let done = sqlx::query(concat!(
        "INSERT INTO moves (",
        move_columns!(),
        ") VALUES ($1, $2, $3, $4, $5, $6, $7, 'booked', $8, $9, $10, $11, $12) ON CONFLICT (id) DO NOTHING"
    ))
    .bind(booking.id.as_str())
    .bind(booking.team.as_str())
    .bind(booking.project.as_str())
    .bind(booking.environment.as_str())
    .bind(booking.from.as_str())
    .bind(booking.to.as_str())
    .bind(megabytes(booking.memory_mb))
    .bind(booking.cause.as_str())
    .bind(millis(booking.booked_at))
    .bind(millis(booking.changed_at))
    .bind(booking.names_at.map(millis))
    .bind(&booking.why)
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(done.rows_affected() == 1)
}

/// Takes the move `id` by `event`, if it may be: a cancellation keeps `why`.
pub(crate) async fn advance(
    tx: &mut Tx,
    id: &MoveId,
    event: MoveEvent,
    now: Timestamp,
    why: Option<&str>,
) -> Result<bool, ServerStoreError> {
    let row: Option<MoveRow> =
        sqlx::query_as(concat!("SELECT ", move_columns!(), " FROM moves WHERE id = $1"))
            .bind(id.as_str())
            .fetch_optional(&mut **tx)
            .await
            .map_err(unavailable)?;
    let Some(moving) = row.map(read).transpose()? else { return Ok(false) };
    let next = moving.phase.after(event).filter(|_| !matches!(event, MoveEvent::Book | MoveEvent::Fail));
    let Some(next) = next else { return Ok(false) };
    if event == MoveEvent::Switch && !switch_placement(tx, &moving, now).await? {
        return Ok(false);
    }
    let why = if event == MoveEvent::Cancel { why } else { moving.why.as_deref() }.map(without_nul);
    sqlx::query("UPDATE moves SET phase = $2, changed_at = $3, why = $4 WHERE id = $1")
        .bind(id.as_str())
        .bind(next.as_str())
        .bind(millis(now))
        .bind(why)
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    Ok(true)
}

/// Starts `app` again on `to`, if it may be, and says which moves of it that ended.
pub(crate) async fn fail_over(
    tx: &mut Tx,
    app: &Placement,
    to: &ServerId,
    cutoff: Timestamp,
    now: Timestamp,
    why: &str,
) -> Result<Option<Vec<Move>>, ServerStoreError> {
    crate::pool::hold_row(tx, &app.server).await?;
    let spread = crate::spreads::spread_there(tx, &app.project, app.environment, to).await?;
    if spread.is_some_and(|phase| phase != SpreadPhase::Serving)
        || !may_fail_over(tx, app, to, cutoff).await?
        || !place_on(tx, app, to, now).await?
    {
        return Ok(None);
    }
    if spread.is_some() {
        crate::spreads::promote(tx, &app.project, to).await?;
    }
    end_caught(tx, app, now, why).await.map(Some)
}

/// Ends, as cancelled with `why`, any move that had switched `app` onto the server it is failing over from, in the
/// failover's transaction, and says which.
async fn end_caught(
    tx: &mut Tx,
    app: &Placement,
    now: Timestamp,
    why: &str,
) -> Result<Vec<Move>, ServerStoreError> {
    let rows: Vec<MoveRow> = sqlx::query_as(concat!(
        "UPDATE moves SET phase = 'cancelled', changed_at = $4, why = $5 \
         WHERE project = $1 AND environment = $2 AND to_server = $3 AND ",
        ended_by_failure!(),
        " RETURNING ",
        move_columns!()
    ))
    .bind(app.project.as_str())
    .bind(app.environment.as_str())
    .bind(app.server.as_str())
    .bind(millis(now))
    .bind(why)
    .fetch_all(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(readable(rows, read))
}
