//! A move's step on Postgres, with the word that tells of it or without, in one transaction (`specs/tla/StepTold.tla`):
//! a write that fails, or a control plane that stops, leaves neither the step nor the word. A step of its phase is taken
//! under the pool's lock. Leading its visitors is one conditional update, which its row's own lock judges.

use weft_domain::{MoveEvent, MoveId, Timestamp, without_nul};
use weft_ports::{ServerStoreError, TellsOfMoves, Word};

use super::{MoveRow, Tx, read, switch_placement};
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
    told(tx, took, word).await
}

/// Keeps what `tx` holds with `word`, or neither: nothing where the step was not taken.
async fn told(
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

/// Whether the move could take the step, which `tx` then holds.
async fn taken(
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
    let Some(next) =
        moving.phase.after(event).filter(|_| !matches!(event, MoveEvent::Book | MoveEvent::Fail))
    else {
        return Ok(false);
    };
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

impl TellsOfMoves<PgStores> for PgStores {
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
}
