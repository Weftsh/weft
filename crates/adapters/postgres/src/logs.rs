use weft_domain::ProjectId;
use weft_ports::{KEPT_LOG_LINES, LogLine, LogStore, LogStoreError, NewLogLine};

use crate::{PgStores, millis, timestamp};

type Row = (i64, String, String, i64, String);

fn unavailable(error: impl std::fmt::Display) -> LogStoreError {
    LogStoreError::Unavailable(error.to_string())
}

fn line((seq, revision, process, at, text): Row) -> LogLine {
    LogLine { seq: u64::try_from(seq).unwrap_or(0), revision, process, at: timestamp(at), text }
}

fn number(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

impl LogStore for PgStores {
    /// One statement for the whole batch, numbered in the order given, then the oldest beyond what is kept
    /// go, in the same transaction.
    async fn append(&self, project: &ProjectId, lines: Vec<NewLogLine>) -> Result<(), LogStoreError> {
        if lines.is_empty() {
            return Ok(());
        }
        let revisions: Vec<&str> = lines.iter().map(|l| l.revision.as_str()).collect();
        let processes: Vec<&str> = lines.iter().map(|l| l.process.as_str()).collect();
        let at: Vec<i64> = lines.iter().map(|l| millis(l.at)).collect();
        let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query(
            "INSERT INTO log_lines (project, revision, process, at, text) \
             SELECT $1, r, p, a, t FROM UNNEST($2::text[], $3::text[], $4::bigint[], $5::text[]) \
             WITH ORDINALITY AS batch(r, p, a, t, n) ORDER BY n",
        )
        .bind(project.as_str())
        .bind(revisions)
        .bind(processes)
        .bind(at)
        .bind(texts)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        sqlx::query(
            "DELETE FROM log_lines WHERE project = $1 AND seq <= \
             (SELECT seq FROM log_lines WHERE project = $1 ORDER BY seq DESC OFFSET $2 LIMIT 1)",
        )
        .bind(project.as_str())
        .bind(number(KEPT_LOG_LINES))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)
    }

    async fn tail(&self, project: &ProjectId, limit: usize) -> Result<Vec<LogLine>, LogStoreError> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT seq, revision, process, at, text FROM \
             (SELECT * FROM log_lines WHERE project = $1 ORDER BY seq DESC LIMIT $2) newest ORDER BY seq",
        )
        .bind(project.as_str())
        .bind(number(limit))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(rows.into_iter().map(line).collect())
    }

    async fn after(
        &self,
        project: &ProjectId,
        seq: u64,
        limit: usize,
    ) -> Result<Vec<LogLine>, LogStoreError> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT seq, revision, process, at, text FROM log_lines \
             WHERE project = $1 AND seq > $2 ORDER BY seq LIMIT $3",
        )
        .bind(project.as_str())
        .bind(i64::try_from(seq).unwrap_or(i64::MAX))
        .bind(number(limit))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(rows.into_iter().map(line).collect())
    }
}
