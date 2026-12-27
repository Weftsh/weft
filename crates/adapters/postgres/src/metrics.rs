use std::collections::BTreeMap;

use weft_domain::{Fullness, MinuteTotals, ProjectId, Timestamp};
use weft_ports::{MetricRow, MetricStore, MetricStoreError, kept_metric_minutes};

use crate::{PgStores, corrupt, readable};

pub(crate) fn unavailable(error: impl std::fmt::Display) -> MetricStoreError {
    MetricStoreError::Unavailable(error.to_string())
}

pub(crate) fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

/// A number the server's runtime may not have told.
type Told = Option<i64>;

/// The columns a minute is read from, in `Row`'s order.
macro_rules! minute_columns {
    () => {
        "revision, server, minute, requests, ok, redirects, client_errors, server_errors, p50_us, \
         p95_us, bytes_out, cpu_ms, memory_mb, fullest_used_mb, fullest_limit_mb"
    };
}
pub(crate) use minute_columns;

pub(crate) type Row = (String, String, i64, i64, i64, i64, i64, i64, i64, i64, i64, Told, Told, Told, Told);

/// A `Row` with the project it is of, last.
type ProjectRow =
    (String, String, i64, i64, i64, i64, i64, i64, i64, i64, i64, Told, Told, Told, Told, String);

pub(crate) fn row(
    (
        revision,
        server,
        minute,
        requests,
        ok,
        redirects,
        client,
        server_errors,
        p50,
        p95,
        bytes,
        cpu,
        memory,
        used,
        limit,
    ): Row,
) -> MetricRow {
    MetricRow {
        revision,
        server,
        minute: unsigned(minute),
        totals: MinuteTotals {
            requests: unsigned(requests),
            ok: unsigned(ok),
            redirects: unsigned(redirects),
            client_errors: unsigned(client),
            server_errors: unsigned(server_errors),
            p50_us: unsigned(p50),
            p95_us: unsigned(p95),
            bytes_out: unsigned(bytes),
            cpu_ms: cpu.map(unsigned),
            memory_mb: memory.map(unsigned),
            fullest: used
                .zip(limit)
                .map(|(used, limit)| Fullness { used_mb: unsigned(used), limit_mb: unsigned(limit) }),
        },
    }
}

/// Each column of a batch of rows, for one `UNNEST`.
#[derive(Default)]
struct Columns<'a> {
    projects: Vec<&'a str>,
    revisions: Vec<&'a str>,
    servers: Vec<&'a str>,
    numbers: [Vec<i64>; 9],
    cpu: Vec<Told>,
    memory: Vec<Told>,
    used: Vec<Told>,
    limit: Vec<Told>,
}

impl<'a> Columns<'a> {
    /// Those of `rows` in the order of their keys, the last of any with the same: one `INSERT` may not write a row twice.
    fn of(rows: &'a [(ProjectId, MetricRow)]) -> Self {
        let keyed = rows.iter().map(|(p, r)| ((p.as_str(), r.minute, &*r.revision, &*r.server), r));
        let in_order: BTreeMap<_, _> = keyed.collect();
        let mut columns = Self::default();
        for ((project, ..), r) in in_order {
            let t = &r.totals;
            columns.projects.push(project);
            columns.revisions.push(&r.revision);
            columns.servers.push(&r.server);
            let values = [
                r.minute,
                t.requests,
                t.ok,
                t.redirects,
                t.client_errors,
                t.server_errors,
                t.p50_us,
                t.p95_us,
                t.bytes_out,
            ];
            for (column, value) in columns.numbers.iter_mut().zip(values) {
                column.push(signed(value));
            }
            columns.cpu.push(t.cpu_ms.map(signed));
            columns.memory.push(t.memory_mb.map(signed));
            columns.used.push(t.fullest.map(|held| signed(held.used_mb)));
            columns.limit.push(t.fullest.map(|held| signed(held.limit_mb)));
        }
        columns
    }
}

impl MetricStore for PgStores {
    /// One statement for the whole batch, each row in place of any for its minute, then the projects' minutes from more
    /// than a day before `now`, or after it, go in the same transaction. It holds the rows of every project until it ends,
    /// so all write theirs in one order, and none waits for an old row that another is deleting: Postgres would end one of
    /// two that wait for each other (`specs/tla/MinuteReports.tla`).
    async fn record_projects(
        &self,
        rows: Vec<(ProjectId, MetricRow)>,
        now: Timestamp,
    ) -> Result<(), MetricStoreError> {
        if rows.is_empty() {
            return Ok(());
        }
        let Columns { mut projects, revisions, servers, numbers, cpu, memory, used, limit } =
            Columns::of(&rows);
        let [minutes, requests, ok, redirects, client, server_errors, p50, p95, bytes] = numbers;
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query(
            "INSERT INTO metric_minutes (project, revision, server, minute, requests, ok, redirects, \
             client_errors, server_errors, p50_us, p95_us, bytes_out, cpu_ms, memory_mb, \
             fullest_used_mb, fullest_limit_mb) \
             SELECT * FROM UNNEST($1::text[], $2::text[], $3::text[], $4::bigint[], $5::bigint[], $6::bigint[], \
             $7::bigint[], $8::bigint[], $9::bigint[], $10::bigint[], $11::bigint[], $12::bigint[], \
             $13::bigint[], $14::bigint[], $15::bigint[], $16::bigint[]) \
             ON CONFLICT (project, minute, revision, server) DO UPDATE SET requests = EXCLUDED.requests, \
             ok = EXCLUDED.ok, redirects = EXCLUDED.redirects, client_errors = EXCLUDED.client_errors, \
             server_errors = EXCLUDED.server_errors, p50_us = EXCLUDED.p50_us, p95_us = EXCLUDED.p95_us, \
             bytes_out = EXCLUDED.bytes_out, cpu_ms = EXCLUDED.cpu_ms, memory_mb = EXCLUDED.memory_mb, \
             fullest_used_mb = EXCLUDED.fullest_used_mb, fullest_limit_mb = EXCLUDED.fullest_limit_mb",
        )
        .bind(&projects)
        .bind(revisions)
        .bind(servers)
        .bind(minutes)
        .bind(requests)
        .bind(ok)
        .bind(redirects)
        .bind(client)
        .bind(server_errors)
        .bind(p50)
        .bind(p95)
        .bind(bytes)
        .bind(cpu)
        .bind(memory)
        .bind(used)
        .bind(limit)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        let window = kept_metric_minutes(now);
        projects.dedup();
        sqlx::query(
            "DELETE FROM metric_minutes WHERE (project, minute, revision, server) IN \
             (SELECT project, minute, revision, server FROM metric_minutes \
             WHERE project = ANY($1) AND (minute < $2 OR minute > $3) FOR UPDATE SKIP LOCKED)",
        )
        .bind(projects)
        .bind(signed(*window.start()))
        .bind(signed(*window.end()))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)
    }

    async fn read(
        &self,
        project: &ProjectId,
        revision: Option<&str>,
        since: u64,
    ) -> Result<Vec<MetricRow>, MetricStoreError> {
        let rows: Vec<Row> = sqlx::query_as(concat!(
            "SELECT ",
            minute_columns!(),
            " FROM metric_minutes \
             WHERE project = $1 AND minute >= $2 AND ($3::text IS NULL OR revision = $3) \
             ORDER BY minute, revision COLLATE \"C\", server COLLATE \"C\""
        ))
        .bind(project.as_str())
        .bind(signed(since))
        .bind(revision)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(rows.into_iter().map(row).collect())
    }

    async fn read_projects(
        &self,
        projects: &[ProjectId],
        since: u64,
    ) -> Result<Vec<(ProjectId, MetricRow)>, MetricStoreError> {
        let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let rows: Vec<ProjectRow> = sqlx::query_as(concat!(
            "SELECT ",
            minute_columns!(),
            ", project FROM metric_minutes \
             WHERE project = ANY($1) AND minute >= $2 \
             ORDER BY project COLLATE \"C\", minute, revision COLLATE \"C\", server COLLATE \"C\""
        ))
        .bind(ids)
        .bind(signed(since))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(
            rows,
            |(
                revision,
                server,
                minute,
                requests,
                ok,
                redirects,
                client,
                errors,
                p50,
                p95,
                bytes,
                cpu,
                memory,
                used,
                limit,
                project,
            )| {
                let project = ProjectId::parse(&project).map_err(|e| corrupt("metric_minutes", e))?;
                let read = (
                    revision, server, minute, requests, ok, redirects, client, errors, p50, p95, bytes, cpu,
                    memory, used, limit,
                );
                Ok::<_, String>((project, row(read)))
            },
        ))
    }
}
