//! Each project's production key, rotated alone, and the generation each revision was given (decision 0187).

use weft_domain::{ProductionKey, ProjectId, RevisionId, Rotation, Timestamp};
use weft_ports::{AppKeyStore, AppKeyStoreError};

use crate::{PgStores, corrupt, millis, timestamp};

pub(crate) fn unavailable(error: impl std::fmt::Display) -> AppKeyStoreError {
    AppKeyStoreError::Unavailable(error.to_string())
}

pub(crate) fn generation(table: &str, kept: i64) -> Result<u32, AppKeyStoreError> {
    u32::try_from(kept).map_err(|_| unavailable(corrupt(table, format!("generation {kept}"))))
}

/// What `read` reads.
macro_rules! rotation_columns {
    () => {
        "generation, rotated_by, rotated_at"
    };
}
pub(crate) use rotation_columns;

/// How often a project's production key was rotated, and by whom last.
pub(crate) const PRODUCTION: &str =
    concat!("SELECT ", rotation_columns!(), " FROM app_key_rotations WHERE project = $1");

/// Gives a revision its generation, unless it has one.
pub(crate) const GIVE: &str = "INSERT INTO app_key_given (project, revision, generation) VALUES ($1, $2, $3) \
     ON CONFLICT (project, revision) DO NOTHING";

/// The generation a revision was given.
pub(crate) const GIVEN: &str = "SELECT generation FROM app_key_given WHERE project = $1 AND revision = $2";

pub(crate) fn read((kept, by, at): (i64, String, i64)) -> Result<ProductionKey, AppKeyStoreError> {
    let generation = generation("app_key_rotations", kept)?;
    Ok(ProductionKey { generation, rotated: Some(Rotation { by, at: timestamp(at) }) })
}

impl AppKeyStore for PgStores {
    async fn production(&self, project: &ProjectId) -> Result<ProductionKey, AppKeyStoreError> {
        let row: Option<(i64, String, i64)> = sqlx::query_as(PRODUCTION)
            .bind(project.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;
        row.map_or_else(|| Ok(ProductionKey::default()), read)
    }

    /// One upsert that adds one to what is kept: of two rotations at once, the second waits on the first's row lock
    /// and adds one to what the first wrote.
    async fn rotate(
        &self,
        project: &ProjectId,
        by: &str,
        at: Timestamp,
    ) -> Result<ProductionKey, AppKeyStoreError> {
        let row: (i64, String, i64) = sqlx::query_as(
            "INSERT INTO app_key_rotations (project, generation, rotated_by, rotated_at) VALUES ($1, 1, $2, $3) \
             ON CONFLICT (project) DO UPDATE SET generation = app_key_rotations.generation + 1, \
             rotated_by = EXCLUDED.rotated_by, rotated_at = EXCLUDED.rotated_at \
             RETURNING generation, rotated_by, rotated_at",
        )
        .bind(project.as_str())
        .bind(by)
        .bind(millis(at))
        .fetch_one(&self.pool)
        .await
        .map_err(unavailable)?;
        read(row)
    }

    /// Insert-if-absent, then read back what is kept, in a statement of its own so it sees a row another build
    /// committed after this one's insert began.
    async fn give(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        given: u32,
    ) -> Result<u32, AppKeyStoreError> {
        sqlx::query(GIVE)
            .bind(project.as_str())
            .bind(revision.as_str())
            .bind(i64::from(given))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        self.given(project, revision)
            .await?
            .ok_or_else(|| unavailable(corrupt("app_key_given", format!("{revision} kept nothing"))))
    }

    async fn given(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> Result<Option<u32>, AppKeyStoreError> {
        let kept: Option<(i64,)> = sqlx::query_as(GIVEN)
            .bind(project.as_str())
            .bind(revision.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;
        kept.map(|(kept,)| generation("app_key_given", kept)).transpose()
    }
}
