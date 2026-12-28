//! A change of a team's edge on Postgres, with the word that tells of it or without, in one transaction
//! (`specs/tla/StepTold.tla`): a write that fails, or a control plane that stops, leaves neither the change nor the word.
//! A choice is made under the pool's lock, as the servers it names are judged as they stand. Turning the edge off, and
//! marking that the team was told its address is kept, are one conditional update each, which its row's own lock judges.

use weft_domain::{EdgeRecord, ServerId, TeamId, Timestamp};
use weft_ports::{EdgeWritten, ServerStoreError, TellsOfEdges, Word};

use super::{EdgeRow, Tx, edge, not_active, revision};
use crate::pool::locked;
use crate::servers::unavailable;
use crate::{PgStores, millis};

/// `EdgeStore::choose_edge` of a holder and a standby, with `word` in the same step.
pub(super) async fn choose(
    stores: &PgStores,
    team: &TeamId,
    at: u64,
    named: [Option<&ServerId>; 2],
    word: Option<&Word>,
) -> Result<EdgeWritten, ServerStoreError> {
    let mut tx = locked(stores).await?;
    let written = chosen(&mut tx, team, at, named).await;
    told(tx, written, word).await
}

/// Keeps what `tx` holds with `word`, or neither: nothing where the edge was not written.
async fn told(
    mut tx: Tx,
    written: Result<EdgeWritten, ServerStoreError>,
    word: Option<&Word>,
) -> Result<EdgeWritten, ServerStoreError> {
    let written = match (written, word) {
        (Ok(done @ EdgeWritten::Done(_)), Some(word)) => {
            crate::tells::say(&mut tx, word).await.map_err(unavailable).map(|()| done)
        }
        (written, _) => written,
    };
    match written {
        Ok(done @ EdgeWritten::Done(_)) => tx.commit().await.map(|()| done).map_err(unavailable),
        // Asked for, not left to the drop: the pool's lock, or the edge's row, is held until it is done.
        not => {
            let undone = tx.rollback().await.map_err(unavailable);
            not.and_then(|refused| undone.map(|()| refused))
        }
    }
}

/// What became of the choice, which `tx` then holds.
async fn chosen(
    tx: &mut Tx,
    team: &TeamId,
    at: u64,
    named: [Option<&ServerId>; 2],
) -> Result<EdgeWritten, ServerStoreError> {
    let now: Option<(i64, Option<i64>)> =
        sqlx::query_as("SELECT revision, ending FROM edges WHERE team = $1 FOR UPDATE")
            .bind(team.as_str())
            .fetch_optional(&mut **tx)
            .await
            .map_err(unavailable)?;
    if now != Some((revision(at), None)) {
        return Ok(EdgeWritten::Stale);
    }
    if let Some(id) = not_active(tx, team, named).await? {
        return Ok(EdgeWritten::NotActive(id));
    }
    let [holder, standby] = named;
    let standby = standby.filter(|s| Some(*s) != holder);
    let row: EdgeRow = sqlx::query_as(concat!(
        "UPDATE edges SET holder = $2, standby = $3, names_left = NULL, revision = revision + 1 \
         WHERE team = $1 RETURNING ",
        edge_columns!()
    ))
    .bind(team.as_str())
    .bind(holder.map(ServerId::as_str))
    .bind(standby.map(ServerId::as_str))
    .fetch_one(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(EdgeWritten::Done(edge(row)?.into()))
}

/// `EdgeStore::end_edge`, by `on`: judged against the edge's row as it is then.
pub(super) async fn ended<'c>(
    on: impl sqlx::PgExecutor<'c>,
    team: &TeamId,
    at: u64,
    when: Timestamp,
) -> Result<EdgeWritten, ServerStoreError> {
    let row: Option<EdgeRow> = sqlx::query_as(concat!(
        "UPDATE edges SET ending = $3, names_left = NULL, revision = revision + 1 \
         WHERE team = $1 AND revision = $2 RETURNING ",
        edge_columns!()
    ))
    .bind(team.as_str())
    .bind(revision(at))
    .bind(millis(when))
    .fetch_optional(on)
    .await
    .map_err(unavailable)?;
    row.map_or(Ok(EdgeWritten::Stale), |row| edge(row).map(|edge| EdgeWritten::Done(edge.into())))
}

impl TellsOfEdges<PgStores> for PgStores {
    async fn choose_edge_telling(
        &self,
        _: &PgStores,
        team: &TeamId,
        at: u64,
        holder: Option<&ServerId>,
        standby: Option<&ServerId>,
        word: &Word,
    ) -> Result<EdgeWritten, ServerStoreError> {
        choose(self, team, at, [holder, standby], Some(word)).await
    }

    async fn end_edge_telling(
        &self,
        _: &PgStores,
        team: &TeamId,
        at: u64,
        when: Timestamp,
        word: &Word,
    ) -> Result<EdgeWritten, ServerStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let written = ended(&mut *tx, team, at, when).await;
        told(tx, written, Some(word)).await
    }

    async fn edge_kept_telling(
        &self,
        _: &PgStores,
        edge: &EdgeRecord,
        at: Timestamp,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let marked = sqlx::query(
            "UPDATE edges SET kept_told = $4 WHERE team = $1 AND address_id = $2 AND revision = $3 AND \
             ending IS NOT NULL AND names_left IS NULL AND kept_told IS NULL",
        )
        .bind(edge.team.as_str())
        .bind(&edge.address_id)
        .bind(revision(edge.revision))
        .bind(millis(at))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        crate::tells::told(tx, marked.rows_affected(), word).await
    }
}
