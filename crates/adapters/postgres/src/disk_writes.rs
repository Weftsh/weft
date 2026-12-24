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
    /// statement, in one transaction.
    async fn record(
        &self,
        project: &ProjectId,
        server: &str,
        measured: Vec<(String, DiskWrites)>,
        at: u64,
    ) -> Result<(), DiskWriteStoreError> {
        let (empty, kept): (Vec<_>, Vec<_>) = measured.into_iter().partition(|(_, writes)| writes.is_empty());
        let gone: Vec<String> = empty.into_iter().map(|(revision, _)| revision).collect();
        let mut revisions = Vec::with_capacity(kept.len());
        let mut writes = Vec::with_capacity(kept.len());
        for (revision, measure) in kept {
            revisions.push(revision);
            writes.push(serde_json::to_string(&measure).map_err(unavailable)?);
        }
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query("DELETE FROM disk_writes WHERE project = $1 AND server = $2 AND revision = ANY($3)")
            .bind(project.as_str())
            .bind(server)
            .bind(gone)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        sqlx::query(
            "INSERT INTO disk_writes (project, revision, server, writes, at) \
             SELECT $1, revision, $2, writes, $5 FROM UNNEST($3::text[], $4::text[]) AS m (revision, writes) \
             ON CONFLICT (project, revision, server) DO UPDATE SET writes = EXCLUDED.writes, at = EXCLUDED.at",
        )
        .bind(project.as_str())
        .bind(server)
        .bind(revisions)
        .bind(writes)
        .bind(signed(at))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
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
