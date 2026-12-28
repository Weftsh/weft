//! Folders uploaded to deploy (decision 0096): each upload's row, with its archive for a team that has no bucket. A
//! deploy marks the row by one conditional `UPDATE`, so two requests naming one upload, through two control planes,
//! make one deployment (`specs/tla/FolderUpload.tla`, `OneDeploy`).

use weft_domain::upload::{MOST_HELD, MOST_HELD_BYTES, SEND_WITHIN};
use weft_domain::{ProjectId, RevisionId, TeamId, Timestamp, Upload, UploadId, UploadPlace};
use weft_ports::{UploadStore, UploadStoreError};

use crate::rows::Columns;
use crate::{PgStores, corrupt, millis, readable, timestamp};

/// The columns an upload is read from, as a macro so every query stays a literal `concat!` builds.
macro_rules! columns {
    () => {
        "id, team, project, bytes, sha256, place, arrived, deployed, created_at"
    };
}
pub(crate) use columns as upload_columns;

/// A deployment's upload.
pub(crate) const OF_REVISION: &str =
    concat!("SELECT ", columns!(), " FROM uploads WHERE project = $1 AND deployed = $2");

fn unavailable(error: impl std::fmt::Display) -> UploadStoreError {
    UploadStoreError::Unavailable(error.to_string())
}

fn bad(what: impl std::fmt::Display) -> UploadStoreError {
    unavailable(corrupt("uploads", what))
}

/// An upload, of a row of its table or of one gathered with other tables' (decision 0265).
pub(crate) fn read<R: Columns>(row: &R) -> Result<Upload, UploadStoreError> {
    let text = |column: &str| row.column::<String>(column).map_err(unavailable);
    let bytes: i64 = row.column("bytes").map_err(unavailable)?;
    let place = text("place")?;
    let deployed: Option<String> = row.column("deployed").map_err(unavailable)?;
    Ok(Upload {
        id: UploadId::parse(&text("id")?).map_err(bad)?,
        team: TeamId::parse(&text("team")?).map_err(bad)?,
        project: ProjectId::parse(&text("project")?).map_err(bad)?,
        bytes: u64::try_from(bytes).map_err(bad)?,
        sha256: text("sha256")?,
        place: UploadPlace::parse(&place).ok_or_else(|| bad(format!("place {place}")))?,
        arrived: row.column("arrived").map_err(unavailable)?,
        deployed: deployed.map(|r| RevisionId::parse(&r).map_err(bad)).transpose()?,
        created_at: timestamp(row.column("created_at").map_err(unavailable)?),
    })
}

fn size(bytes: u64) -> Result<i64, UploadStoreError> {
    i64::try_from(bytes).map_err(|_| unavailable("an upload larger than Postgres counts"))
}

impl UploadStore for PgStores {
    /// Counts what the control plane keeps of the team in the statement that inserts, under an advisory lock on the
    /// team, so uploads made at once, through two control planes, never pass its share (`Upload::fits_beside`).
    async fn create(&self, upload: &Upload) -> Result<bool, UploadStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        if upload.place == UploadPlace::ControlPlane {
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('uploads:' || $1, 0))")
                .bind(upload.team.as_str())
                .execute(&mut *tx)
                .await
                .map_err(unavailable)?;
        }
        let made = sqlx::query(
            "INSERT INTO uploads (id, team, project, bytes, sha256, place, arrived, deployed, created_at) \
             SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9 WHERE $6 = 'bucket' OR (\
             SELECT count(*) < $10 AND coalesce(sum(bytes), 0) + $4 <= $11 FROM uploads \
             WHERE team = $2 AND place = 'control-plane' AND (arrived OR created_at > $12))",
        )
        .bind(upload.id.as_str())
        .bind(upload.team.as_str())
        .bind(upload.project.as_str())
        .bind(size(upload.bytes)?)
        .bind(&upload.sha256)
        .bind(upload.place.name())
        .bind(upload.arrived)
        .bind(upload.deployed.as_ref().map(RevisionId::as_str))
        .bind(millis(upload.created_at))
        .bind(i64::from(MOST_HELD))
        .bind(size(MOST_HELD_BYTES)?)
        .bind(millis(upload.created_at.minus(SEND_WITHIN)))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(made.rows_affected() == 1)
    }

    async fn get(&self, team: &TeamId, id: &UploadId) -> Result<Option<Upload>, UploadStoreError> {
        let row = sqlx::query(concat!("SELECT ", columns!(), " FROM uploads WHERE id = $1 AND team = $2"))
            .bind(id.as_str())
            .bind(team.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;
        row.as_ref().map(read).transpose()
    }

    async fn hold(&self, team: &TeamId, id: &UploadId, archive: Vec<u8>) -> Result<bool, UploadStoreError> {
        let bytes = u64::try_from(archive.len()).unwrap_or(u64::MAX);
        let done = sqlx::query(
            "UPDATE uploads SET archive = $3, arrived = true \
             WHERE id = $1 AND team = $2 AND place = 'control-plane' AND NOT arrived AND bytes = $4",
        )
        .bind(id.as_str())
        .bind(team.as_str())
        .bind(archive)
        .bind(size(bytes)?)
        .execute(&self.pool.carrying(bytes))
        .await
        .map_err(unavailable)?;
        Ok(done.rows_affected() == 1)
    }

    /// Asks how large it is first: the read of it has time for that much.
    async fn archive(&self, team: &TeamId, id: &UploadId) -> Result<Option<Vec<u8>>, UploadStoreError> {
        let Some(upload) = self.get(team, id).await? else { return Ok(None) };
        let row: Option<(Option<Vec<u8>>,)> =
            sqlx::query_as("SELECT archive FROM uploads WHERE id = $1 AND team = $2 AND arrived")
                .bind(id.as_str())
                .bind(team.as_str())
                .fetch_optional(&self.pool.carrying(upload.bytes))
                .await
                .map_err(unavailable)?;
        Ok(row.and_then(|(archive,)| archive))
    }

    async fn deploy(
        &self,
        team: &TeamId,
        id: &UploadId,
        project: &ProjectId,
        revision: &RevisionId,
        made_since: Timestamp,
    ) -> Result<Option<Upload>, UploadStoreError> {
        let row = sqlx::query(concat!(
            "UPDATE uploads SET deployed = $4 \
             WHERE id = $1 AND team = $2 AND project = $3 AND deployed IS NULL AND created_at >= $5 \
             AND (place = 'bucket' OR arrived) RETURNING ",
            columns!()
        ))
        .bind(id.as_str())
        .bind(team.as_str())
        .bind(project.as_str())
        .bind(revision.as_str())
        .bind(millis(made_since))
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.as_ref().map(read).transpose()
    }

    async fn for_revision(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> Result<Option<Upload>, UploadStoreError> {
        let row = sqlx::query(OF_REVISION)
            .bind(project.as_str())
            .bind(revision.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;
        row.as_ref().map(read).transpose()
    }

    async fn remove(&self, team: &TeamId, id: &UploadId) -> Result<(), UploadStoreError> {
        sqlx::query("DELETE FROM uploads WHERE id = $1 AND team = $2")
            .bind(id.as_str())
            .bind(team.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    async fn due(
        &self,
        undeployed: Timestamp,
        deployed: Timestamp,
        each: usize,
        most: usize,
    ) -> Result<Vec<Upload>, UploadStoreError> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM (SELECT ",
            columns!(),
            ", row_number() OVER (PARTITION BY team ORDER BY created_at, id) AS turn FROM uploads \
             WHERE (deployed IS NULL AND created_at < $1) OR (deployed IS NOT NULL AND created_at < $2)) due \
             WHERE turn <= $3 ORDER BY turn, created_at, id LIMIT $4"
        ))
        .bind(millis(undeployed))
        .bind(millis(deployed))
        .bind(i64::try_from(each).unwrap_or(i64::MAX))
        .bind(i64::try_from(most).unwrap_or(i64::MAX))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(&rows, read))
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<Upload>, UploadStoreError> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM uploads WHERE team = $1 ORDER BY created_at, id"
        ))
        .bind(team.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(&rows, read))
    }
}
