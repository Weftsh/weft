//! A move's step on Postgres, with the word that tells of it or without, in one transaction (`specs/tla/StepTold.tla`):
//! a write that fails, or a control plane that stops, leaves neither the step nor the word. A step of its phase is taken
//! under the pool's lock. Leading its visitors is one conditional update, which its row's own lock judges.

use weft_domain::{Move, MoveCause, MoveEvent, MoveId, SpreadPhase, Standing, Timestamp, without_nul};
use weft_ports::{FailedApp, OnlyWhile, ServerStoreError, TellsOfMoves, Word};

use super::{MoveRow, Tx, end_caught, may_fail_over, read, switch_placement};
use crate::failover_unread::{end_moves_of, end_spread_of};
use crate::figures::land;
use crate::pool::locked;
use crate::servers::unavailable;
use crate::{PgStores, millis};

/// `MoveStore::advance`, with `word` in the same step.
pub(super) async fn step(
    stores: &PgStores,
    id: &MoveId,
    event: MoveEvent,
    now: Timestamp,
    why: Option<&str>,
    word: Option<&Word>,
) -> Result<bool, ServerStoreError> {
    let mut tx = locked(stores).await?;
    let took = taken(&mut tx, id, event, now, why).await;
    told(tx, took.map(|moving| moving.is_some()), word).await
}

/// Whether `moving`, which `tx` has called off, stopped the drain it was part of: its server takes apps again.
async fn freed(tx: &mut Tx, moving: &Move) -> Result<bool, ServerStoreError> {
    // A move off a busy server (decision 0093) left it taking apps, and one for memory is part of no drain.
    let autoscaler = moving.cause == MoveCause::Autoscaler;
    Ok(moving.cause != MoveCause::Memory
        && crate::stand::stood(tx, &moving.from, Standing::Draining, Standing::Active, autoscaler).await?)
}

/// Keeps what `tx` holds with `word`, or neither: nothing where the step was not taken.
pub(super) async fn told(
    mut tx: Tx,
    took: Result<bool, ServerStoreError>,
    word: Option<&Word>,
) -> Result<bool, ServerStoreError> {
    let took = match took {
        Ok(true) => match word {
            Some(word) => crate::tells::say(&mut tx, word).await.map_err(unavailable).map(|()| true),
            None => Ok(true),
        },
        other => other,
    };
    match took {
        Ok(true) => tx.commit().await.map(|()| true).map_err(unavailable),
        // Asked for, not left to the drop: the pool's lock, or the move's row, is held until it is done.
        not => {
            let undone = tx.rollback().await;
            not.and(undone.map(|()| false).map_err(unavailable))
        }
    }
}

/// The move as it was before the step, if it could take it, which `tx` then holds.
async fn taken(
    tx: &mut Tx,
    id: &MoveId,
    event: MoveEvent,
    now: Timestamp,
    why: Option<&str>,
) -> Result<Option<Move>, ServerStoreError> {
    let row: Option<MoveRow> =
        sqlx::query_as(concat!("SELECT ", move_columns!(), " FROM moves WHERE id = $1"))
            .bind(id.as_str())
            .fetch_optional(&mut **tx)
            .await
            .map_err(unavailable)?;
    let Some(moving) = row.map(read).transpose()? else { return Ok(None) };
    let Some(next) =
        moving.phase.after(event).filter(|_| !matches!(event, MoveEvent::Book | MoveEvent::Fail))
    else {
        return Ok(None);
    };
    if event == MoveEvent::Switch && !switch_placement(tx, &moving, now).await? {
        return Ok(None);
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
    Ok(Some(moving))
}

/// `MoveStore::lead`, by `on`: whether this call is the one that leads the move, judged against its row as it is then.
pub(super) async fn led<'c>(
    on: impl sqlx::PgExecutor<'c>,
    id: &MoveId,
    at: Timestamp,
) -> Result<bool, ServerStoreError> {
    let done = sqlx::query(
        "UPDATE moves SET led_at = $2 WHERE id = $1 AND led_at IS NULL AND phase IN ('switched', 'started')",
    )
    .bind(id.as_str())
    .bind(millis(at))
    .execute(on)
    .await
    .map_err(unavailable)?;
    Ok(done.rows_affected() == 1)
}

/// The word of an app that starts elsewhere, and that of the move its caller read as ending with it.
type FailoverWords<'a> = (&'a Word, Option<(&'a MoveId, &'a Word)>);

/// `MoveStore::fail_over`, with `words` in the same step.
pub(super) async fn fail_over(
    stores: &PgStores,
    failed: FailedApp<'_>,
    words: Option<FailoverWords<'_>>,
) -> Result<bool, ServerStoreError> {
    let mut tx = locked(stores).await?;
    let took = failed_over(&mut tx, failed, words).await;
    told(tx, took, words.map(|(word, _)| word)).await
}

/// Whether the app could start elsewhere, which `tx` then holds, with the word of the move that ended with it.
async fn failed_over(
    tx: &mut Tx,
    FailedApp { app, to, memory_mb, cutoff, now, why }: FailedApp<'_>,
    words: Option<FailoverWords<'_>>,
) -> Result<bool, ServerStoreError> {
    // An agent's call writes its server's row without the pool's lock: holding that row, a call lands wholly
    // before this read of who is quiet or after the app has moved (`FailOver` in specs/tla/ServerFailover.tla).
    sqlx::query("SELECT 1 FROM servers WHERE id = $1 FOR UPDATE")
        .bind(app.server.as_str())
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    // First, as either may hold the very room the app is to land on. `told` undoes both where the app stays.
    end_spread_of(tx, app, to).await?;
    end_moves_of(tx, app, now, why).await?;
    let spread = crate::spreads::spread_there(tx, &app.project, app.environment, to).await?;
    if spread.is_some_and(|phase| phase != SpreadPhase::Serving) {
        return Ok(false);
    }
    if !may_fail_over(tx, app, to, memory_mb, cutoff).await? || !land(tx, app, to, memory_mb, now).await? {
        return Ok(false);
    }
    if spread.is_some() {
        crate::spreads::gone(tx, &app.project, to).await?;
    }
    let ended = end_caught(tx, app, now, why).await?;
    let Some((_, stopped)) = words else { return Ok(true) };
    for id in &ended {
        // The caller has not read this move, and the next pass can: `told` undoes all of the step until then.
        let Some((_, word)) = stopped.filter(|(known, _)| known.as_str() == id) else { return Ok(false) };
        crate::tells::say(tx, word).await.map_err(unavailable)?;
    }
    Ok(true)
}

impl TellsOfMoves<PgStores> for PgStores {
    async fn book_telling(
        &self,
        _: &PgStores,
        booking: Move,
        only: OnlyWhile<'_>,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        super::booking::book(self, booking, only, Some(word)).await
    }

    async fn advance_telling(
        &self,
        _: &PgStores,
        id: &MoveId,
        event: MoveEvent,
        now: Timestamp,
        why: Option<&str>,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        step(self, id, event, now, why, Some(word)).await
    }

    async fn cancel_telling(
        &self,
        _: &PgStores,
        id: &MoveId,
        now: Timestamp,
        why: Option<&str>,
        frees: &Word,
        stays: &Word,
    ) -> Result<bool, ServerStoreError> {
        let mut tx = locked(self).await?;
        let took = match taken(&mut tx, id, MoveEvent::Cancel, now, why).await {
            Ok(Some(moving)) => freed(&mut tx, &moving).await.map(Some),
            other => other.map(|_| None),
        };
        let word = if matches!(took, Ok(Some(true))) { frees } else { stays };
        told(tx, took.map(|freed| freed.is_some()), Some(word)).await
    }

    async fn lead_telling(
        &self,
        _: &PgStores,
        id: &MoveId,
        at: Timestamp,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let took = led(&mut *tx, id, at).await;
        told(tx, took, Some(word)).await
    }

    async fn fail_over_telling(
        &self,
        _: &PgStores,
        failed: FailedApp<'_>,
        word: &Word,
        stopped: Option<(&MoveId, &Word)>,
    ) -> Result<bool, ServerStoreError> {
        fail_over(self, failed, Some((word, stopped))).await
    }
}
