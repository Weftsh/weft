//! Booking a move (`MoveStore::book`, `book_drain` and `book_even`, and `TellsOfMoves::book_telling`), judged under the
//! pool's lock in the transaction that records it, and the newest move of an app, which says whether it has rested
//! (decision 0246).

use weft_domain::autoscale_even::EvenSeen;
use weft_domain::{EnvTarget, Move, Need, ProjectId};
use weft_ports::{OnlyWhile, ServerStoreError, Word};

use super::told::told;
use super::{MoveRow, Tx, exists, read};
use crate::pool::{locked_for, megabytes};
use crate::room::{has_room, taken};
use crate::servers::unavailable;
use crate::{PgStores, millis};

/// Whether `booking` may be booked, read under the pool's lock.
async fn may_book(tx: &mut Tx, booking: &Move) -> Result<bool, ServerStoreError> {
    // What is set aside for the app where it is placed, and whether the target's agent takes figures.
    let aside: Option<(i64, bool)> = sqlx::query_as(
        "SELECT p.memory_mb, t.takes_memory FROM placements p JOIN servers t ON t.id = $4 \
         WHERE p.project = $1 AND p.environment = $2 AND p.server = $3",
    )
    .bind(booking.project.as_str())
    .bind(booking.environment.as_str())
    .bind(booking.from.as_str())
    .bind(booking.to.as_str())
    .fetch_optional(&mut **tx)
    .await
    .map_err(unavailable)?;
    let as_it_needs = aside.is_some_and(|(set_aside, takes_memory)| {
        u64::try_from(set_aside).is_ok_and(|mb| booking.holds_what_it_needs(mb, takes_memory))
    });
    let target_takes_it = exists(
        tx,
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM servers WHERE id = $1 AND standing = 'active' AND team = $2 \
             AND (labels IS NULL OR $3 = ANY (string_to_array(labels, ','))))",
        )
        .bind(booking.to.as_str())
        .bind(booking.team.as_str())
        .bind(Need::for_environment(booking.environment).label.as_str()),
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
    let fits = has_room(tx, &booking.to, booking.memory_mb).await?;
    Ok(as_it_needs && target_takes_it && !in_the_way && !spread_there && fits)
}

/// Whether the pool is still as `seen` when the move of `booking`'s app was decided, read under the pool's lock: the app
/// has rested, no move of the team is under way, and each server holds what it held.
async fn as_seen(tx: &mut Tx, booking: &Move, seen: &EvenSeen) -> Result<bool, ServerStoreError> {
    let in_the_way = exists(
        tx,
        sqlx::query_scalar(concat!(
            "SELECT EXISTS (SELECT 1 FROM moves WHERE team = $1 AND (",
            under_way!(),
            " OR (project = $2 AND environment = $3 AND changed_at > $4)))"
        ))
        .bind(booking.team.as_str())
        .bind(booking.project.as_str())
        .bind(booking.environment.as_str())
        .bind(millis(seen.rested_since)),
    )
    .await?;
    let ids: Vec<&str> = seen.servers.iter().map(|s| s.id.as_str()).collect();
    let totals: Vec<Option<i64>> = seen.servers.iter().map(|s| s.memory_total_mb.map(megabytes)).collect();
    let reserved: Vec<i64> = seen.servers.iter().map(|s| megabytes(s.memory_reserved_mb)).collect();
    let productions: Vec<bool> = seen.servers.iter().map(|s| s.takes_productions).collect();
    let changed = exists(
        tx,
        sqlx::query_scalar(concat!(
            "SELECT EXISTS (SELECT 1 FROM unnest($2::text[], $3::bigint[], $4::bigint[], $5::boolean[]) \
             AS seen (id, total, reserved, productions) WHERE NOT EXISTS (SELECT 1 FROM servers s \
             WHERE s.id = seen.id AND s.team = $1 AND s.standing = 'active' \
             AND s.memory_mb IS NOT DISTINCT FROM seen.total \
             AND (s.labels IS NULL OR $6 = ANY (string_to_array(s.labels, ','))) = seen.productions \
             AND ",
            taken!("s.id"),
            " = seen.reserved))"
        ))
        .bind(booking.team.as_str())
        .bind(ids)
        .bind(totals)
        .bind(reserved)
        .bind(productions)
        .bind(Need::for_environment(EnvTarget::Production).label.as_str()),
    )
    .await?;
    Ok(!in_the_way && !changed)
}

/// Whether the server `booking` leaves drains for its cause, or for nobody recorded, read under the pool's lock.
async fn drained_for(tx: &mut Tx, booking: &Move) -> Result<bool, ServerStoreError> {
    exists(
        tx,
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM servers WHERE id = $1 AND standing = 'draining' \
             AND coalesce(drained_by, $2) = $2)",
        )
        .bind(booking.from.as_str())
        .bind(booking.cause.as_str()),
    )
    .await
}

/// Books `booking` if it may be, `only` while that holds too, and its project was not deleted, with `word` in the same
/// step.
pub(super) async fn book(
    stores: &PgStores,
    booking: Move,
    only: OnlyWhile<'_>,
    word: Option<&Word>,
) -> Result<bool, ServerStoreError> {
    let Some(mut tx) = locked_for(stores, &booking.project).await? else { return Ok(false) };
    let took = booked(&mut tx, &booking, only).await;
    told(tx, took, word).await
}

/// Whether the move could be booked, which `tx` then holds.
async fn booked(tx: &mut Tx, booking: &Move, only: OnlyWhile<'_>) -> Result<bool, ServerStoreError> {
    let allowed = may_book(tx, booking).await?
        && match only {
            OnlyWhile::Allowed => true,
            OnlyWhile::Drained => drained_for(tx, booking).await?,
            OnlyWhile::Seen(seen) => as_seen(tx, booking, seen).await?,
        };
    if !allowed {
        return Ok(false);
    }
    let done = sqlx::query(concat!(
        "INSERT INTO moves (",
        move_columns!(),
        ") VALUES ($1, $2, $3, $4, $5, $6, $7, 'booked', $8, $9, $10, $11, $12, $13) ON CONFLICT (id) DO NOTHING"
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
    .bind(booking.led_at.map(millis))
    .bind(&booking.why)
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(done.rows_affected() == 1)
}

pub(super) async fn last_move(
    stores: &PgStores,
    project: &ProjectId,
    environment: EnvTarget,
) -> Result<Option<Move>, ServerStoreError> {
    let row: Option<MoveRow> = sqlx::query_as(concat!(
        "SELECT ",
        move_columns!(),
        " FROM moves WHERE project = $1 AND environment = $2 ORDER BY booked_at DESC, id DESC LIMIT 1"
    ))
    .bind(project.as_str())
    .bind(environment.as_str())
    .fetch_optional(&stores.pool)
    .await
    .map_err(unavailable)?;
    row.map(read).transpose()
}
