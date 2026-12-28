//! A spread begun or ended on Postgres, and a failed server's dropped, with the words that tell of them or without, in one
//! transaction under the pool's lock (`specs/tla/StepTold.tla`): a write that fails, or a control plane that stops, leaves
//! every spread as it was and no word.

use std::collections::BTreeMap;

use weft_domain::{ProjectId, ServerId, Spread, SpreadEvent, SpreadPhase, Timestamp};
use weft_ports::{ServerStoreError, TellsOfSpreads, Word};

use crate::pool::{locked, locked_for};
use crate::servers::unavailable;
use crate::spreads::{SpreadRow, gone, may_set_aside, read, spread_columns};
use crate::{PgStores, corrupt, millis};

type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

/// `SpreadStore::drop_on`; with `words`, of their projects alone and each told of in the same step.
pub(crate) async fn step(
    stores: &PgStores,
    server: &ServerId,
    cutoff: Timestamp,
    words: Option<&BTreeMap<ProjectId, Word>>,
) -> Result<Vec<Spread>, ServerStoreError> {
    let mut tx = locked(stores).await?;
    let ended = dropped(&mut tx, server, cutoff, words).await;
    Ok(kept(tx, ended.map(Some)).await?.unwrap_or_default())
}

/// Keeps what `tx` holds where a step was taken, and undoes it where none was or one failed.
async fn kept<T>(tx: Tx, step: Result<Option<T>, ServerStoreError>) -> Result<Option<T>, ServerStoreError> {
    match step {
        Ok(Some(took)) => tx.commit().await.map(|()| Some(took)).map_err(unavailable),
        // Asked for, not left to the drop: the pool's lock is held until it is done.
        not => {
            let undone = tx.rollback().await.map_err(unavailable);
            not.and_then(|none| undone.map(|()| none))
        }
    }
}

/// `SpreadStore::spread`, with `word` in the same step.
pub(crate) async fn begin(
    stores: &PgStores,
    spread: &Spread,
    cutoff: Timestamp,
    word: Option<&Word>,
) -> Result<bool, ServerStoreError> {
    let Some(mut tx) = locked_for(stores, &spread.project).await? else { return Ok(false) };
    let begins = begun(&mut tx, spread, cutoff, word).await;
    Ok(kept(tx, begins).await?.is_some())
}

/// Whether `spread` could start, which `tx` then holds with its word.
async fn begun(
    tx: &mut Tx,
    spread: &Spread,
    cutoff: Timestamp,
    word: Option<&Word>,
) -> Result<Option<()>, ServerStoreError> {
    let home: Option<(String, i64)> = sqlx::query_as(
        "SELECT server, memory_mb FROM placements WHERE project = $1 AND environment = 'production'",
    )
    .bind(spread.project.as_str())
    .fetch_optional(&mut **tx)
    .await
    .map_err(unavailable)?;
    let Some((home, home_mb)) = home.filter(|(server, _)| server != spread.server.as_str()) else {
        return Ok(None);
    };
    let home_mb = u64::try_from(home_mb).map_err(|e| unavailable(corrupt("placements", e)))?;
    let Some(memory_mb) = may_set_aside(tx, spread, (&home, home_mb), cutoff).await? else {
        return Ok(None);
    };
    sqlx::query(concat!(
        "INSERT INTO spreads (",
        spread_columns!(),
        ") VALUES ($1, $2, $3, $4, 'starting', $5, NULL)"
    ))
    .bind(spread.team.as_str())
    .bind(spread.project.as_str())
    .bind(spread.server.as_str())
    .bind(memory_mb)
    .bind(millis(spread.made_at))
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    if let Some(word) = word {
        crate::tells::say(tx, word).await.map_err(unavailable)?;
    }
    Ok(Some(()))
}

/// `SpreadStore::advance_spread`, with the word that holds in the same step, the first of a spread that is gone and the
/// second of any other: the phase the spread went to, or `None` where it took no step.
pub(crate) async fn advance(
    stores: &PgStores,
    project: &ProjectId,
    server: &ServerId,
    event: SpreadEvent,
    words: Option<(&Word, &Word)>,
) -> Result<Option<SpreadPhase>, ServerStoreError> {
    if !matches!(event, SpreadEvent::Serve | SpreadEvent::End | SpreadEvent::Gone) {
        return Ok(None);
    }
    let mut tx = locked(stores).await?;
    let went = advanced(&mut tx, project, server, event, words).await;
    kept(tx, went).await
}

async fn advanced(
    tx: &mut Tx,
    project: &ProjectId,
    server: &ServerId,
    event: SpreadEvent,
    words: Option<(&Word, &Word)>,
) -> Result<Option<SpreadPhase>, ServerStoreError> {
    let row: Option<(String, Option<i64>)> =
        sqlx::query_as("SELECT phase, left_at FROM spreads WHERE project = $1 AND server = $2")
            .bind(project.as_str())
            .bind(server.as_str())
            .fetch_optional(&mut **tx)
            .await
            .map_err(unavailable)?;
    let next = row
        .filter(|(_, left_at)| event != SpreadEvent::Gone || left_at.is_some())
        .and_then(|(phase, _)| SpreadPhase::parse(&phase))
        .and_then(|phase| phase.after(event));
    let Some(next) = next else { return Ok(None) };
    if next == SpreadPhase::None {
        gone(tx, project, server).await?;
    } else {
        sqlx::query("UPDATE spreads SET phase = $3, left_at = NULL WHERE project = $1 AND server = $2")
            .bind(project.as_str())
            .bind(server.as_str())
            .bind(next.as_str())
            .execute(&mut **tx)
            .await
            .map_err(unavailable)?;
    }
    if let Some((gone, leaves)) = words {
        let word = if next == SpreadPhase::None { gone } else { leaves };
        crate::tells::say(tx, word).await.map_err(unavailable)?;
    }
    Ok(Some(next))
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

    async fn spread_telling(
        &self,
        _: &PgStores,
        spread: Spread,
        cutoff: Timestamp,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        begin(self, &spread, cutoff, Some(word)).await
    }

    async fn end_telling(
        &self,
        _: &PgStores,
        project: &ProjectId,
        server: &ServerId,
        gone: &Word,
        leaves: &Word,
    ) -> Result<Option<SpreadPhase>, ServerStoreError> {
        advance(self, project, server, SpreadEvent::End, Some((gone, leaves))).await
    }
}
