//! A failed server's spreads dropped on Postgres, with the words that tell of them or without, in one transaction under
//! the pool's lock (`specs/tla/StepTold.tla`): a write that fails, or a control plane that stops, leaves every spread
//! and no word.

use std::collections::BTreeMap;

use weft_domain::{ProjectId, ServerId, Spread, Timestamp};
use weft_ports::{ServerStoreError, TellsOfSpreads, Word};

use crate::pool::locked;
use crate::servers::unavailable;
use crate::spreads::{SpreadRow, read, spread_columns};
use crate::{PgStores, millis};

type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

/// `SpreadStore::drop_on`; with `words`, of their projects alone and each told of in the same step.
pub(crate) async fn step(
    stores: &PgStores,
    server: &ServerId,
    cutoff: Timestamp,
    words: Option<&BTreeMap<ProjectId, Word>>,
) -> Result<Vec<Spread>, ServerStoreError> {
    let mut tx = locked(stores).await?;
    match dropped(&mut tx, server, cutoff, words).await {
        Ok(ended) => tx.commit().await.map(|()| ended).map_err(unavailable),
        // Asked for, not left to the drop: the pool's lock is held until it is done.
        Err(error) => {
            tx.rollback().await.map_err(unavailable)?;
            Err(error)
        }
    }
}

/// The spreads that `tx` ended, oldest first, and wrote the words of.
async fn dropped(
    tx: &mut Tx,
    server: &ServerId,
    cutoff: Timestamp,
    words: Option<&BTreeMap<ProjectId, Word>>,
) -> Result<Vec<Spread>, ServerStoreError> {
    // As `fail_over` does: holding the server's row, an agent's call lands wholly before this read of whether it is
    // quiet or after its spreads are dropped.
    sqlx::query("SELECT 1 FROM servers WHERE id = $1 FOR UPDATE")
        .bind(server.as_str())
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    let told: Option<Vec<&str>> = words.map(|words| words.keys().map(ProjectId::as_str).collect());
    let rows: Vec<SpreadRow> = sqlx::query_as(concat!(
        "DELETE FROM spreads WHERE server = $1 AND ($3::text[] IS NULL OR project = ANY($3)) \
         AND EXISTS (SELECT 1 FROM servers WHERE id = $1 AND last_seen <= $2) RETURNING ",
        spread_columns!()
    ))
    .bind(server.as_str())
    .bind(millis(cutoff))
    .bind(told)
    .fetch_all(&mut **tx)
    .await
    .map_err(unavailable)?;
    // The lists leave out a row that does not read, so nobody has a word for it, and it is not among these to hold them up.
    // ast-grep-ignore: list-read-fails-whole -- these rows were deleted: one left out would be gone and nobody told.
    let mut ended = rows.into_iter().map(read).collect::<Result<Vec<Spread>, _>>()?;
    ended.sort_by(|a, b| (a.made_at, &a.project).cmp(&(b.made_at, &b.project)));
    for word in ended.iter().filter_map(|spread| words?.get(&spread.project)) {
        crate::tells::say(tx, word).await.map_err(unavailable)?;
    }
    Ok(ended)
}

impl TellsOfSpreads<PgStores> for PgStores {
    async fn drop_on_telling(
        &self,
        _: &PgStores,
        server: &ServerId,
        cutoff: Timestamp,
        words: &BTreeMap<ProjectId, Word>,
    ) -> Result<Vec<Spread>, ServerStoreError> {
        step(self, server, cutoff, Some(words)).await
    }
}
