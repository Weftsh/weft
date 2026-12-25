//! The share links each project's team made (decision 0186): a record of each, never the link itself.

use weft_domain::{ProjectId, Revocation, ShareLinkRecord, Timestamp};
use weft_ports::{ShareLinkStore, ShareLinkStoreError};

use crate::{PgStores, corrupt, millis, readable, timestamp};

macro_rules! columns {
    () => {
        "id, branch, made_by, made_at, expires_at, revoked_by, revoked_at"
    };
}

type Row = (String, String, String, i64, i64, Option<String>, Option<i64>);

/// What a routing table names a revoked link by (`revoked`).
macro_rules! revoked_columns {
    () => {
        "project, id"
    };
}
pub(crate) use revoked_columns;

/// Which links a routing table names: the revoked ones that run out after `$after`, a parameter.
macro_rules! revoked_and_named {
    ($after:literal) => {
        concat!("revoked_at IS NOT NULL AND expires_at > ", $after)
    };
}
pub(crate) use revoked_and_named;

pub(crate) fn revoked((project, id): (String, String)) -> Result<(ProjectId, String), String> {
    ProjectId::parse(&project).map(|project| (project, id)).map_err(|e| corrupt("share_links", e))
}

pub(crate) fn unavailable(error: impl std::fmt::Display) -> ShareLinkStoreError {
    ShareLinkStoreError::Unavailable(error.to_string())
}

fn read(
    (id, branch, made_by, made_at, expires_at, revoked_by, revoked_at): Row,
) -> Result<ShareLinkRecord, ShareLinkStoreError> {
    let revoked = match (revoked_by, revoked_at) {
        (Some(by), Some(at)) => Some(Revocation { by, at: timestamp(at) }),
        (None, None) => None,
        _ => return Err(unavailable(corrupt("share_links", format!("{id} is half revoked")))),
    };
    Ok(ShareLinkRecord {
        id,
        branch,
        made_by,
        made_at: timestamp(made_at),
        expires_at: timestamp(expires_at),
        revoked,
    })
}

impl ShareLinkStore for PgStores {
    /// Counts and writes in one transaction, under an advisory lock on the project's links.
    async fn add(
        &self,
        project: &ProjectId,
        link: ShareLinkRecord,
        (most, ends_after): (usize, Timestamp),
    ) -> Result<(), ShareLinkStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('share_links:' || $1, 0))")
            .bind(project.as_str())
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let kept: i64 =
            sqlx::query_scalar("SELECT count(*) FROM share_links WHERE project = $1 AND expires_at > $2")
                .bind(project.as_str())
                .bind(millis(ends_after))
                .fetch_one(&mut *tx)
                .await
                .map_err(unavailable)?;
        let kept = usize::try_from(kept).unwrap_or(usize::MAX);
        if let Some(over) = kept.checked_sub(most) {
            let last: Option<i64> = sqlx::query_scalar(
                "SELECT expires_at FROM share_links WHERE project = $1 AND expires_at > $2 \
                 ORDER BY expires_at LIMIT 1 OFFSET $3",
            )
            .bind(project.as_str())
            .bind(millis(ends_after))
            .bind(i64::try_from(over).unwrap_or(i64::MAX))
            .fetch_optional(&mut *tx)
            .await
            .map_err(unavailable)?;
            tx.rollback().await.map_err(unavailable)?;
            return Err(ShareLinkStoreError::Full { kept, ends: last.map_or(ends_after, timestamp) });
        }
        sqlx::query(
            "INSERT INTO share_links (id, project, branch, made_by, made_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&link.id)
        .bind(project.as_str())
        .bind(&link.branch)
        .bind(&link.made_by)
        .bind(millis(link.made_at))
        .bind(millis(link.expires_at))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)
    }

    async fn list(
        &self,
        project: &ProjectId,
        ends_after: Timestamp,
    ) -> Result<Vec<ShareLinkRecord>, ShareLinkStoreError> {
        let rows: Vec<Row> = sqlx::query_as(concat!(
            "SELECT ",
            columns!(),
            " FROM share_links WHERE project = $1 AND expires_at > $2 ORDER BY made_at DESC, id DESC"
        ))
        .bind(project.as_str())
        .bind(millis(ends_after))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, read))
    }

    /// One conditional update: of two revocations at once, the second waits on the first's row lock, finds the link
    /// revoked and changes nothing, so both read back the first.
    async fn revoke(
        &self,
        project: &ProjectId,
        id: &str,
        by: &str,
        at: Timestamp,
    ) -> Result<Option<ShareLinkRecord>, ShareLinkStoreError> {
        sqlx::query(
            "UPDATE share_links SET revoked_by = $3, revoked_at = $4 \
             WHERE project = $1 AND id = $2 AND revoked_at IS NULL",
        )
        .bind(project.as_str())
        .bind(id)
        .bind(by)
        .bind(millis(at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        let row: Option<Row> = sqlx::query_as(concat!(
            "SELECT ",
            columns!(),
            " FROM share_links WHERE project = $1 AND id = $2"
        ))
        .bind(project.as_str())
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.map(read).transpose()
    }

    async fn revoked(
        &self,
        projects: &[ProjectId],
        ends_after: Timestamp,
    ) -> Result<Vec<(ProjectId, String)>, ShareLinkStoreError> {
        let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let rows: Vec<(String, String)> = sqlx::query_as(concat!(
            "SELECT ",
            revoked_columns!(),
            " FROM share_links WHERE project = ANY($1) AND ",
            revoked_and_named!("$2"),
            " ORDER BY project, id"
        ))
        .bind(&ids)
        .bind(millis(ends_after))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, revoked))
    }
}
