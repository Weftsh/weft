use std::collections::BTreeMap;

use weft_domain::{DiskWrites, ProjectId};
use weft_ports::{DiskWriteStore, DiskWriteStoreError};

use crate::{PgStores, readable};

fn unavailable(error: impl std::fmt::Display) -> DiskWriteStoreError {
    DiskWriteStoreError::Unavailable(error.to_string())
}

fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// Takes back what `$1` said of the revisions it now measured with nothing written, which are those with no writes in
/// `$4`. It first holds the rows of all it names, in one order, those `KEEP` writes too: of two reports of one server at
/// once, the second waits at the first row they share and holds none the first goes on to (`specs/tla/DiskReports.tla`).
const TAKE_BACK: &str = "WITH held AS MATERIALIZED (\
         SELECT d.project, d.revision, m.writes FROM disk_writes d \
         JOIN UNNEST($2::text[], $3::text[], $4::text[]) AS m (project, revision, writes) \
         ON d.project = m.project AND d.revision = m.revision \
         WHERE d.server = $1 ORDER BY d.project COLLATE \"C\", d.revision COLLATE \"C\" FOR UPDATE OF d) \
     DELETE FROM disk_writes d USING held WHERE held.writes IS NULL \
     AND d.project = held.project AND d.revision = held.revision AND d.server = $1";

/// Keeps the others as sent at `$5`, in the same order.
const KEEP: &str = "INSERT INTO disk_writes (project, revision, server, writes, at) \
     SELECT project, revision, $1, writes, $5 \
     FROM UNNEST($2::text[], $3::text[], $4::text[]) AS m (project, revision, writes) \
     WHERE writes IS NOT NULL ORDER BY project COLLATE \"C\", revision COLLATE \"C\" \
     ON CONFLICT (project, revision, server) DO UPDATE SET writes = EXCLUDED.writes, at = EXCLUDED.at";

/// What each revision wrote, on all its servers together, from a row for each server.
pub(crate) fn by_revision(rows: Vec<(String, String)>) -> BTreeMap<String, DiskWrites> {
    let mut read: BTreeMap<String, DiskWrites> = BTreeMap::new();
    let measured = readable(rows, |(revision, writes)| {
        serde_json::from_str::<DiskWrites>(&writes).map(|writes| (revision, writes))
    });
    for (revision, measure) in measured {
        let merged = read.remove(&revision).unwrap_or_default().merged(measure);
        read.insert(revision, merged);
    }
    read
}

impl DiskWriteStore for PgStores {
    /// The revisions measured with nothing written go and the others are kept in place of what was, each in one
    /// statement, in one transaction, or none at all where nothing was measured.
    async fn record_all(
        &self,
        server: &str,
        measured: Vec<(ProjectId, String, DiskWrites)>,
        at: u64,
    ) -> Result<(), DiskWriteStoreError> {
        // Of a revision named twice the last: Postgres refuses to write one row twice in a statement.
        let measured: BTreeMap<(ProjectId, String), DiskWrites> =
            measured.into_iter().map(|(project, revision, writes)| ((project, revision), writes)).collect();
        if measured.is_empty() {
            return Ok(());
        }
        let mut projects = Vec::with_capacity(measured.len());
        let mut revisions = Vec::with_capacity(measured.len());
        let mut writes = Vec::with_capacity(measured.len());
        for ((project, revision), measure) in measured {
            projects.push(project.to_string());
            revisions.push(revision);
            let kept = (!measure.is_empty()).then(|| serde_json::to_string(&measure));
            writes.push(kept.transpose().map_err(unavailable)?);
        }
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let named =
            |statement| sqlx::query(statement).bind(server).bind(&projects).bind(&revisions).bind(&writes);
        named(TAKE_BACK).execute(&mut *tx).await.map_err(unavailable)?;
        named(KEEP).bind(signed(at)).execute(&mut *tx).await.map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)
    }

    async fn read(
        &self,
        project: &ProjectId,
        since: u64,
    ) -> Result<BTreeMap<String, DiskWrites>, DiskWriteStoreError> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT revision, writes FROM disk_writes WHERE project = $1 AND at >= $2 \
             ORDER BY revision COLLATE \"C\", server COLLATE \"C\"",
        )
        .bind(project.as_str())
        .bind(signed(since))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(by_revision(rows))
    }
}
