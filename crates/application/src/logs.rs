//! A project's log stream: lines the agents send, redacted on the server before they leave it, kept by the
//! control plane, read by `weft logs` and the MCP tool; and each build's output, kept with its deployment and
//! read by `weft deployments logs`.

use std::collections::BTreeMap;

use weft_domain::{PLAIN_VARIABLES, ProjectId, RevisionId, SiteProgram, Text, Timestamp};
use weft_ports::{KEPT_BUILD_LINES, LogLine, LogStore, LogStoreError, NewLogLine};

/// Values shorter than this are not redacted: a variable set to `1` or `true` would blank half the log.
pub const SHORTEST_REDACTED: usize = 6;
/// The most lines one agent call may send.
pub const MAX_LINES_PER_BATCH: usize = 1_000;
/// The longest line kept; longer ones are cut.
pub const MAX_LINE_LEN: usize = 4_096;
/// The most lines one read returns.
pub const MAX_LINES_PER_READ: usize = 1_000;

/// `text` with every occurrence of the given values replaced by `[redacted]`, and of each line of one that has several:
/// logs are sent line by line, so a private key or a certificate is never whole in what is redacted. Where two overlap,
/// one `[redacted]` stands for both, so neither is left half shown.
pub fn redact<'a>(text: &str, values: impl IntoIterator<Item = &'a str>) -> String {
    let words = values.into_iter().flat_map(told_by);
    hide(text, words.flat_map(|word| starts_of(text, word).map(|at| (at, at + word.len()))).collect())
}

/// `text` with `value` replaced by `[redacted]` wherever it begins, by as much of it as is there: for what was cut short,
/// which can end inside the value and have something else after it. Fewer than [`SHORTEST_REDACTED`] bytes of it stay.
pub fn redact_cut(text: &str, value: &str) -> String {
    let begins = value.get(..value.ceil_char_boundary(SHORTEST_REDACTED)).unwrap_or(value);
    if begins.len() < SHORTEST_REDACTED {
        return text.to_owned();
    }
    let there = |at: usize| {
        let same = text
            .get(at..)
            .unwrap_or_default()
            .chars()
            .zip(value.chars())
            .take_while(|(said, own)| said == own);
        (at, at + same.map(|(said, _)| said.len_utf8()).sum::<usize>())
    };
    hide(text, starts_of(text, begins).map(there).collect())
}

/// Where `word`, which is not empty, stands in `text`, also where one begins inside another.
fn starts_of<'t>(text: &'t str, word: &'t str) -> impl Iterator<Item = usize> + 't {
    let next = word.chars().next().map_or(1, char::len_utf8);
    let mut from = 0;
    std::iter::from_fn(move || {
        let at = from + text.get(from..)?.find(word)?;
        from = at + next;
        Some(at)
    })
}

/// `text` with one `[redacted]` for each of the stretches `found`, from a byte up to another, that overlap or stand alone.
fn hide(text: &str, mut found: Vec<(usize, usize)>) -> String {
    found.sort_unstable();
    let (mut said, mut end) = (String::with_capacity(text.len()), 0);
    for (starts, ends) in found {
        if starts >= end {
            said.push_str(text.get(end..starts).unwrap_or_default());
            said.push_str("[redacted]");
        }
        end = end.max(ends);
    }
    said.push_str(text.get(end..).unwrap_or_default());
    said
}

/// What gives `value` away: itself, and each of its lines when it has several, but for the lines that open and close a
/// PEM block, which say only what it is.
fn told_by(value: &str) -> impl Iterator<Item = &str> {
    let lines = value.contains('\n').then(|| value.lines().map(str::trim)).into_iter().flatten();
    let lines = lines.filter(|line| !opens_or_closes_a_block(line));
    std::iter::once(value).chain(lines).filter(|word| word.len() >= SHORTEST_REDACTED)
}

/// `-----BEGIN CERTIFICATE-----` and the like, with nothing but its words between the dashes.
fn opens_or_closes_a_block(line: &str) -> bool {
    let words = line.strip_prefix("-----").and_then(|rest| rest.strip_suffix("-----"));
    let words = words.and_then(|words| words.strip_prefix("BEGIN ").or_else(|| words.strip_prefix("END ")));
    words
        .is_some_and(|words| words.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b' '))
}

/// The values of a build's variables that are secrets: all of them but those the platform gives that are no
/// secret (where the API is, the project's name) and the release a site's program is fetched at (`HUGO_VERSION`,
/// `ZOLA_VERSION`, decision 0157), which a log may show. A value another variable holds too is still a secret.
pub fn secrets(env: &BTreeMap<String, String>) -> impl Iterator<Item = &str> {
    let plain = |name: &str| {
        PLAIN_VARIABLES.contains(&name) || SiteProgram::ALL.iter().any(|program| program.variable() == name)
    };
    env.iter().filter(move |(name, _)| !plain(name)).map(|(_, value)| value.as_str())
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LogsError {
    #[error("at most {MAX_LINES_PER_BATCH} lines at a time")]
    TooMany,
    #[error("{0}")]
    Store(#[from] LogStoreError),
}

/// The ports the log use cases need.
#[derive(Debug)]
pub struct Logs<'a, S> {
    pub store: &'a S,
}

impl<S: LogStore> Logs<'_, S> {
    /// Keeps what an agent sent of its apps at `now`, each line cut to `MAX_LINE_LEN`, and none from a time yet to come.
    pub async fn record_projects(
        &self,
        lines: Vec<(ProjectId, NewLogLine)>,
        now: Timestamp,
    ) -> Result<(), LogsError> {
        if lines.len() > MAX_LINES_PER_BATCH {
            return Err(LogsError::TooMany);
        }
        if lines.is_empty() {
            return Ok(());
        }
        let as_kept = |line: NewLogLine| NewLogLine {
            text: Text::<MAX_LINE_LEN>::from(line.text).into(),
            at: Timestamp::told(line.at.as_millis(), now),
            ..line
        };
        let lines = lines.into_iter().map(|(project, line)| (project, as_kept(line))).collect();
        Ok(self.store.append_projects(lines).await?)
    }

    /// As `record_projects`, of one project.
    pub async fn record(
        &self,
        project: &ProjectId,
        lines: Vec<NewLogLine>,
        now: Timestamp,
    ) -> Result<(), LogsError> {
        self.record_projects(lines.into_iter().map(|line| (project.clone(), line)).collect(), now).await
    }

    /// The newest `limit` lines, or the lines after `after`, oldest first.
    pub async fn read(
        &self,
        project: &ProjectId,
        after: Option<u64>,
        limit: usize,
    ) -> Result<Vec<LogLine>, LogsError> {
        let limit = limit.clamp(1, MAX_LINES_PER_READ);
        Ok(match after {
            Some(seq) => self.store.after(project, seq, limit).await?,
            None => self.store.tail(project, limit).await?,
        })
    }

    /// A deployment's build output, oldest first: its newest `limit` lines, or the first `limit` after `after`.
    /// Without a limit, the whole of what is kept.
    pub async fn build_log(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        after: Option<u64>,
        limit: Option<usize>,
    ) -> Result<Vec<LogLine>, LogsError> {
        let limit = limit.unwrap_or(KEPT_BUILD_LINES).clamp(1, KEPT_BUILD_LINES);
        let Some(after) = after else {
            let mut all = self.store.build_log(project, revision.as_str(), 0, KEPT_BUILD_LINES).await?;
            return Ok(all.split_off(all.len().saturating_sub(limit)));
        };
        Ok(self.store.build_log(project, revision.as_str(), after, limit).await?)
    }

    /// What one process printed after `after`, oldest first, at most `limit` lines, and where to read from next:
    /// past every line read, the process's own and the others it passed over, so a reader following it reads
    /// each line of the stream once. A run's output is read this way (decision 0083).
    pub async fn of_process(
        &self,
        project: &ProjectId,
        process: &str,
        after: u64,
        limit: usize,
    ) -> Result<(Vec<LogLine>, u64), LogsError> {
        let (limit, mut next, mut found) = (limit.clamp(1, MAX_LINES_PER_READ), after, Vec::new());
        // The stream keeps `KEPT_LOG_LINES`, so this reads a handful of pages at most.
        loop {
            let page = self.store.after(project, next, MAX_LINES_PER_READ).await?;
            let full = page.len() == MAX_LINES_PER_READ;
            for line in page {
                next = line.seq;
                if line.process == process {
                    found.push(line);
                    if found.len() == limit {
                        return Ok((found, next));
                    }
                }
            }
            if !full {
                return Ok((found, next));
            }
        }
    }
}

#[cfg(test)]
#[path = "logs_tests.rs"]
mod tests;
