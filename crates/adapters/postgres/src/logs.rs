use std::collections::BTreeSet;

use sqlx::{Postgres, Transaction};
use weft_domain::{ProjectId, without_nul};
use weft_ports::{
    BUILD_PROCESS, KEPT_BUILD_LINES, KEPT_BUILDS, KEPT_LOG_LINES, LogLine, LogStore, LogStoreError,
    NewLogLine,
};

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

/// Each column of a batch of lines, in the order sent, for one `UNNEST`.
#[derive(Default)]
struct Columns<'a> {
    projects: Vec<&'a str>,
    revisions: Vec<&'a str>,
    processes: Vec<&'a str>,
    at: Vec<i64>,
    texts: Vec<&'a str>,
}

impl<'a> Columns<'a> {
    fn of(lines: impl Iterator<Item = &'a (ProjectId, NewLogLine)>) -> Self {
        let mut columns = Self::default();
        for (project, line) in lines {
            columns.projects.push(project.as_str());
            columns.revisions.push(&line.revision);
            columns.processes.push(&line.process);
            columns.at.push(millis(line.at));
            columns.texts.push(&line.text);
        }
        columns
    }
}

/// Adds a batch of lines, numbered in the order given.
pub(crate) const ADD: &str = "INSERT INTO log_lines (project, revision, process, at, text) \
     SELECT o, r, p, a, t FROM UNNEST($1::text[], $2::text[], $3::text[], $4::bigint[], $5::text[]) \
     WITH ORDINALITY AS batch(o, r, p, a, t, n) ORDER BY n";

/// Takes out the oldest lines of each project beyond what is kept. One look through the index for each project, whatever
/// Postgres thinks of the table's size.
pub(crate) const DROP_OLDEST: &str = "DELETE FROM log_lines WHERE seq = ANY(ARRAY(SELECT old.seq FROM UNNEST($1::text[]) AS named(project) \
     CROSS JOIN LATERAL (SELECT seq FROM log_lines WHERE project = named.project \
      ORDER BY seq DESC OFFSET $2 LIMIT 1) AS newest_to_go \
     CROSS JOIN LATERAL (SELECT seq FROM log_lines WHERE project = named.project \
      AND seq <= newest_to_go.seq FOR UPDATE SKIP LOCKED) AS old))";

/// The projects a batch starts a build of.
pub(crate) const STARTING: &str = "SELECT DISTINCT project FROM UNNEST($1::text[], $2::text[]) AS named(project, revision) \
     WHERE NOT EXISTS (SELECT 1 FROM build_log_lines AS kept \
      WHERE kept.project = named.project AND kept.revision = named.revision)";

/// Adds a batch of build lines, numbered in the order given.
pub(crate) const ADD_TO_BUILDS: &str = "INSERT INTO build_log_lines (project, revision, at, text) \
     SELECT o, r, a, t FROM UNNEST($1::text[], $2::text[], $3::bigint[], $4::text[]) \
     WITH ORDINALITY AS batch(o, r, a, t, n) ORDER BY n";

/// Takes out the oldest lines of each build beyond what is kept.
pub(crate) const DROP_OLDEST_OF_BUILDS: &str = "DELETE FROM build_log_lines WHERE seq = ANY(ARRAY(SELECT old.seq \
     FROM UNNEST($1::text[], $2::text[]) AS named(project, revision) \
     CROSS JOIN LATERAL (SELECT seq FROM build_log_lines WHERE project = named.project \
      AND revision = named.revision ORDER BY seq DESC OFFSET $3 LIMIT 1) AS newest_to_go \
     CROSS JOIN LATERAL (SELECT seq FROM build_log_lines WHERE project = named.project \
      AND revision = named.revision AND seq <= newest_to_go.seq FOR UPDATE SKIP LOCKED) AS old))";

/// Takes out the lines of each project's oldest builds beyond those kept.
pub(crate) const DROP_OLDEST_BUILDS: &str = "DELETE FROM build_log_lines WHERE seq = ANY(ARRAY(SELECT old.seq \
     FROM UNNEST($1::text[]) AS starting(project) \
     CROSS JOIN LATERAL (SELECT revision FROM build_log_lines WHERE project = starting.project \
      GROUP BY revision ORDER BY max(seq) DESC OFFSET $2) AS gone \
     CROSS JOIN LATERAL (SELECT seq FROM build_log_lines WHERE project = starting.project \
      AND revision = gone.revision FOR UPDATE SKIP LOCKED) AS old))";

impl LogStore for PgStores {
    /// One statement for the whole batch, numbered in the order given, then the oldest of each project beyond what is
    /// kept go, in the same transaction. It holds the lines it deletes until it ends, so it passes by those another batch
    /// is deleting: Postgres would end one of two that wait for each other (`specs/tla/LogBatches.tla`).
    async fn append_projects(&self, lines: Vec<(ProjectId, NewLogLine)>) -> Result<(), LogStoreError> {
        if lines.is_empty() {
            return Ok(());
        }
        let clean = |line: NewLogLine| NewLogLine { text: without_nul(line.text), ..line };
        let lines: Vec<_> = lines.into_iter().map(|(project, line)| (project, clean(line))).collect();
        let Columns { projects, revisions, processes, at, texts } = Columns::of(lines.iter());
        let named: BTreeSet<&str> = projects.iter().copied().collect();
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query(ADD)
            .bind(projects)
            .bind(revisions)
            .bind(processes)
            .bind(at)
            .bind(texts)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        sqlx::query(DROP_OLDEST)
            .bind(Vec::from_iter(named))
            .bind(number(KEPT_LOG_LINES))
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let builds = Columns::of(lines.iter().filter(|(_, line)| line.process == BUILD_PROCESS));
        if !builds.projects.is_empty() {
            keep_builds(&mut tx, builds).await?;
        }
        tx.commit().await.map_err(unavailable)
    }

    async fn build_log(
        &self,
        project: &ProjectId,
        revision: &str,
        after: u64,
        limit: usize,
    ) -> Result<Vec<LogLine>, LogStoreError> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT seq, revision, 'build'::text, at, text FROM build_log_lines \
             WHERE project = $1 AND revision = $2 AND seq > $3 ORDER BY seq LIMIT $4",
        )
        .bind(project.as_str())
        .bind(revision)
        .bind(i64::try_from(after).unwrap_or(i64::MAX))
        .bind(number(limit))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(rows.into_iter().map(line).collect())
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

/// Keeps build lines a second time, as their revisions' build logs: each revision's newest lines, and, of each project
/// the batch starts a build of, only the builds written to last.
async fn keep_builds(tx: &mut Transaction<'_, Postgres>, lines: Columns<'_>) -> Result<(), LogStoreError> {
    let Columns { projects, revisions, at, texts, .. } = lines;
    let named: BTreeSet<(&str, &str)> = projects.iter().copied().zip(revisions.iter().copied()).collect();
    let (of, builds): (Vec<&str>, Vec<&str>) = named.into_iter().unzip();
    let starting: Vec<String> = sqlx::query_scalar(STARTING)
        .bind(&of)
        .bind(&builds)
        .fetch_all(&mut **tx)
        .await
        .map_err(unavailable)?;
    sqlx::query(ADD_TO_BUILDS)
        .bind(projects)
        .bind(revisions)
        .bind(at)
        .bind(texts)
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    sqlx::query(DROP_OLDEST_OF_BUILDS)
        .bind(of)
        .bind(builds)
        .bind(number(KEPT_BUILD_LINES))
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    if !starting.is_empty() {
        sqlx::query(DROP_OLDEST_BUILDS)
            .bind(starting)
            .bind(number(KEPT_BUILDS))
            .execute(&mut **tx)
            .await
            .map_err(unavailable)?;
    }
    Ok(())
}
