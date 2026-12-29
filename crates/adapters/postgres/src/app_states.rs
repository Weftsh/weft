//! Each server's last word on the apps it serves (decision 0097): a row per server with when it said it, and a row per
//! app, replaced whole in one transaction, and only by a word said later. TLS/ACME standing rides on the word
//! (decision 0210).

use std::collections::BTreeMap;
use std::time::Duration;

use weft_domain::{
    Awake, OverMemory, ProjectId, ServerApp, ServerApps, ServerId, ServerTls, StandsInFor, TeamId, Timestamp,
};
use weft_ports::{AppStateStore, AppStateStoreError};

use crate::{PgStores, corrupt, readable};

fn unavailable(error: impl std::fmt::Display) -> AppStateStoreError {
    AppStateStoreError::Unavailable(error.to_string())
}

fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

/// Writes when a server spoke, unless what is there was said later or for another team.
pub(crate) const KEEP_WORD: &str = "INSERT INTO app_state_words (server, team, at, tls) VALUES ($1, $2, $3, $4) \
     ON CONFLICT (server) DO UPDATE SET at = EXCLUDED.at, tls = EXCLUDED.tls \
     WHERE app_state_words.team = EXCLUDED.team AND app_state_words.at <= EXCLUDED.at RETURNING server";
/// Takes out what it said of its apps before, and writes what it says now.
pub(crate) const DROP_APPS: &str = "DELETE FROM app_states WHERE server = $1";
pub(crate) const ADD_APPS: &str = "INSERT INTO app_states (server, project, revision, awake, last_visit, \
     freeze_after_seconds, stands_in_for, stands_in_failed, over_memory_last, over_memory_limit_mb, over_memory_times) \
     SELECT $1, * FROM UNNEST($2::text[], $3::text[], $4::text[], $5::bigint[], $6::bigint[], $7::text[], $8::text[], \
     $9::bigint[], $10::bigint[], $11::bigint[]) \
     ON CONFLICT (server, project, revision) DO NOTHING";

/// A server's word and one of its apps, which a server that serves nothing has none of. What it says of its hosts'
/// certificates is on one of its rows alone.
pub(crate) type WordRow = (
    String,
    i64,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
);

/// The rows of a team's (`$1`) words said since `$2`, in one query, so each server's apps are those of the word it
/// read. A word's certificates may be as long as its server cares to make them and its apps thousands: they are sent
/// with the first of its apps, never again with each.
macro_rules! word_rows {
    () => {
        "SELECT w.server, w.at, \
                CASE WHEN row_number() OVER (PARTITION BY w.server ORDER BY s.project, s.revision) = 1 \
                     THEN w.tls END AS tls, \
                s.project, s.revision, s.awake, s.last_visit, s.freeze_after_seconds, \
                s.stands_in_for, s.stands_in_failed, \
                s.over_memory_last, s.over_memory_limit_mb, s.over_memory_times \
         FROM app_state_words w LEFT JOIN app_states s ON s.server = w.server \
         WHERE w.team = $1 AND w.at >= $2 \
         ORDER BY w.server COLLATE \"C\", s.project COLLATE \"C\", s.revision COLLATE \"C\""
    };
}
pub(crate) use word_rows;

/// The columns of `word_rows!` and their order, for a statement that gathers its rows.
macro_rules! word_columns {
    () => {
        "server, at, tls, project, revision, awake, last_visit, freeze_after_seconds, stands_in_for, stands_in_failed, \
         over_memory_last, over_memory_limit_mb, over_memory_times"
    };
}
pub(crate) use word_columns;

macro_rules! word_order {
    () => {
        "server COLLATE \"C\", project COLLATE \"C\", revision COLLATE \"C\""
    };
}
pub(crate) use word_order;

/// That an app went over its memory, from its three columns: written together, or none of them.
fn over_memory(last: Option<i64>, limit_mb: Option<i64>, times: Option<i64>) -> Option<OverMemory> {
    let last = Timestamp::from_millis(unsigned(last?));
    Some(OverMemory { last, limit_mb: unsigned(limit_mb?), times: unsigned(times?) })
}

/// Each server's word, from the rows of `word_rows!`.
pub(crate) fn words(rows: Vec<WordRow>) -> Vec<ServerApps> {
    let rows = readable(rows, |row| {
        ServerId::parse(&row.0).map(|server| (server, row)).map_err(|e| corrupt("app_state_words", e))
    });
    let mut read: BTreeMap<ServerId, ServerApps> = BTreeMap::new();
    for (server, row) in rows {
        let over_memory = over_memory(row.10, row.11, row.12);
        let (_, at, tls, project, revision, awake, last_visit, freeze_after, stands_in_for, failed, ..) = row;
        let word = read.entry(server.clone()).or_insert_with(|| ServerApps {
            server: server.clone(),
            at: Timestamp::from_millis(unsigned(at)),
            apps: Vec::new(),
            tls: ServerTls::default(),
        });
        if let Some(tls) = tls {
            // Advice for a person, not what an app's state rests on: a control plane of another release may have
            // written what this one cannot read, and the team's servers are listed all the same.
            word.tls = serde_json::from_str(&tls).unwrap_or_default();
        }
        let (Some(project), Some(revision), Some(awake)) = (project, revision, awake) else { continue };
        // One app in words this release cannot read is one its server says nothing of, beside those it does.
        word.apps.extend(readable([(server, project, awake)], |(_, project, awake)| {
            Ok::<_, String>(ServerApp {
                project: ProjectId::parse(&project).map_err(|e| corrupt("app_states", e))?,
                revision: revision.clone(),
                awake: Awake::parse(&awake)
                    .ok_or_else(|| corrupt("app_states", format!("`{awake}` is not a state")))?,
                last_visit: last_visit.map(|at| Timestamp::from_millis(unsigned(at))),
                freeze_after: freeze_after.map(|seconds| Duration::from_secs(unsigned(seconds))),
                stands_in_for: stands_in_for
                    .clone()
                    .map(|revision| StandsInFor { revision, failed: failed.clone().map(Into::into) }),
                over_memory,
            })
        }));
    }
    read.into_values().collect()
}

impl PgStores {
    /// The rows of `team`'s words said since `since`.
    async fn word_rows(&self, team: &TeamId, since: Timestamp) -> Result<Vec<WordRow>, AppStateStoreError> {
        sqlx::query_as(word_rows!())
            .bind(team.as_str())
            .bind(signed(since.as_millis()))
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)
    }
}

impl AppStateStore for PgStores {
    /// The server's row is written first, only when what it holds was said no later, for the same team: that takes the
    /// row's lock, so a second word for the same server waits for this one and is then judged against it.
    async fn record(&self, team: &TeamId, said: ServerApps) -> Result<(), AppStateStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let tls = serde_json::to_string(&said.tls).map_err(unavailable)?;
        let kept: Option<(String,)> = sqlx::query_as(KEEP_WORD)
            .bind(said.server.as_str())
            .bind(team.as_str())
            .bind(signed(said.at.as_millis()))
            .bind(tls)
            .fetch_optional(&mut *tx)
            .await
            .map_err(unavailable)?;
        if kept.is_none() {
            return tx.rollback().await.map_err(unavailable);
        }
        sqlx::query(DROP_APPS).bind(said.server.as_str()).execute(&mut *tx).await.map_err(unavailable)?;
        let mut columns = (vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
        for app in &said.apps {
            columns.0.push(app.project.as_str().to_owned());
            columns.1.push(app.revision.clone());
            columns.2.push(app.awake.as_str().to_owned());
            columns.3.push(app.last_visit.map(|at| signed(at.as_millis())));
            columns.4.push(app.freeze_after.map(|after| signed(after.as_secs())));
            let stands_in = app.stands_in_for.as_ref();
            columns.5.push(stands_in.map(|other| other.revision.clone()));
            columns.6.push(stands_in.and_then(|other| other.failed.clone().map(String::from)));
            let over = app.over_memory.as_ref();
            columns.7.push(over.map(|over| signed(over.last.as_millis())));
            columns.8.push(over.map(|over| signed(over.limit_mb)));
            columns.9.push(over.map(|over| signed(over.times)));
        }
        sqlx::query(ADD_APPS)
            .bind(said.server.as_str())
            .bind(columns.0)
            .bind(columns.1)
            .bind(columns.2)
            .bind(columns.3)
            .bind(columns.4)
            .bind(columns.5)
            .bind(columns.6)
            .bind(columns.7)
            .bind(columns.8)
            .bind(columns.9)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)
    }

    async fn read(&self, team: &TeamId, since: Timestamp) -> Result<Vec<ServerApps>, AppStateStoreError> {
        Ok(words(self.word_rows(team, since).await?))
    }
}

#[cfg(test)]
#[path = "app_states_tests.rs"]
mod tests;
