//! Static gate: whatever changes rows of a Postgres table with a `team` (or `team_id`) column holds them to that column:
//! in the `WHERE` of its own `UPDATE` or `DELETE`, equal to what the caller gave, or, in an upsert, by the columns the
//! conflict is on or `AND table.team = EXCLUDED.team`. By id alone it is a cross-tenant IDOR (PR #81: `UPDATE
//! marketplace_backups … WHERE id = $1`), and by nothing an upsert takes another team's row.
//!
//! A row whose key is one across every team, once the caller has found it under its own, may be held by that key
//! ([`BY_KEY`]), and a loop of the control plane's own by nothing ([`SWEEPS`]). A new table is held to its team instead.
//!
//! What it cannot read it refuses: a query put together as the program runs, a table a macro names, `MERGE`, `TRUNCATE`,
//! and a table made from another. What it does not see, and a review must: a value bound to `team` that is not the
//! caller's team, a key in [`BY_KEY`] nobody looked up under a team first, a `SELECT` with no team, a table whose rows
//! are a team's only through its project or server (it has no `team` column), and what a trigger, a function or a `DO`
//! block in a migration changes.

use std::collections::BTreeSet;
use std::path::Path;

use crate::migrations;

#[path = "team_sql_parse.rs"]
pub(crate) mod parse;
#[path = "team_sql_rust.rs"]
pub(crate) mod rust;

use parse::{Mutation, NOT_WRITTEN_HERE, is_team, mutations, read_migration, tokens};
use rust::written;

const ADAPTER: &str = "crates/adapters/postgres/src";
/// The migrations are the repo's own files, listed by its `build.rs` and run whole.
const RUNS_MIGRATIONS: &str = "crates/adapters/postgres/src/migrate.rs";

/// A table, a column that may hold its rows in place of `team`, and why.
const BY_KEY: &[(&str, &str, &str)] = &[
    ("abuse_reports", "id", "an operator settles any team's report"),
    ("abuse_reports", "project", "one across teams; a stranger's report is counted on the project it names"),
    ("alert_addresses", "token_digest", "the secret in the link mailed to the address says whose it is"),
    ("alerts", "id", "one across teams; the delivery loop leased it"),
    ("allowance_taken", "id", "one across teams; the caller took it under its own"),
    ("background_jobs", "id", "one across teams; the caller locked the job it settles"),
    ("background_jobs", "project", "a project deleted, found under its team"),
    ("github_installations", "id", "GitHub's own; only GitHub's signed word removes one"),
    ("moves", "id", "one across teams; the caller read the move under a lock"),
    ("moves", "project", "one across teams; found under its team first"),
    ("network_projects", "project", "a project deleted, found under its team"),
    ("projects", "id", "one across teams; the caller found the project under its team"),
    ("server_connections", "id", "one across teams; its sealed key, or its host's, kept again"),
    ("servers", "id", "one across teams; what a server's own call, or the pool under its lock, says of it"),
    ("spreads", "project", "one across teams; found under its team first"),
    ("spreads", "server", "one across teams; a server that drains or failed, under the pool's lock"),
    ("uploads", "project", "a project deleted, found under its team"),
];

/// The statements, each by how it starts, that are every team's rows' on purpose, or that this gate reads as such.
const SWEEPS: &[(&str, &str)] = &[
    (
        "DELETE FROM agent_rollout_servers WHERE NOT (server = ANY($1::text[]))",
        "the one rollout is every team's, and its servers are saved whole",
    ),
    (
        "INSERT INTO agent_rollout_servers (server, team, previous, taken_at, health, healthy_at, detail) SELECT",
        "the same: every team's servers in the rollout, as the control plane read them",
    ),
    (
        "UPDATE alerts SET tries = tries + 1, due = $2 WHERE id IN (SELECT id FROM alerts WHERE due <= $1",
        "the delivery loop leases what is due",
    ),
    (
        "UPDATE webhook_deliveries SET tries = tries + 1, status = 'delivering', due = $2, lease_until = $2 \
         WHERE id IN (SELECT id FROM webhook_deliveries WHERE id IN (SELECT id FROM (",
        "the webhook delivery loop leases what is due, across teams; end/prune hold to team",
    ),
    (
        "DELETE FROM background_jobs WHERE (state = 'done' AND settled_at <= $1 - $2) OR (state = 'dead'",
        "jobs long settled are forgotten",
    ),
    ("DELETE FROM alert_confirmations WHERE at <= $1", "confirmation mails older than a day are forgotten"),
    (
        "DELETE FROM api_tokens USING deleted_projects gone WHERE gone.id = ANY($1) AND api_tokens.team = gone.team AND ",
        "tokens held to projects just deleted, each project's by the team it was in",
    ),
    (
        "UPDATE moves SET phase = 'cancelled', changed_at = $4, why = $5 \
         WHERE project = $1 AND environment = $2 AND to_server = $3 AND ",
        "one project's; what ends its `WHERE` is a macro's, one condition",
    ),
];

/// An entry of [`BY_KEY`] (its table and key) or of [`SWEEPS`] (its start, and nothing) some statement needs.
type Needed = BTreeSet<(&'static str, &'static str)>;

/// Finds what changes rows of a team table without holding them to a team in the Postgres adapter's production sources.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let tables = team_tables(root, &mut problems);
    if tables.is_empty() {
        return problems;
    }
    let files = match collect_rs(&root.join(ADAPTER)) {
        Ok(files) => files,
        Err(error) => return vec![format!("{ADAPTER} cannot be read: {error}")],
    };
    let mut needed = Needed::new();
    for path in files {
        let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        if production_source(&rel)
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            problems.extend(read_source(&rel, &text, &tables, &mut needed));
        }
    }
    // Left behind by its statement, an exemption would let the next one on that table by unread.
    if root.join(RUNS_MIGRATIONS).is_file() {
        let keys = BY_KEY.iter().map(|(table, key, _)| (*table, *key));
        let unneeded = keys.chain(SWEEPS.iter().map(|(sweep, _)| (*sweep, "")));
        problems.extend(unneeded.filter(|entry| !needed.contains(entry)).map(|(of, key)| {
            format!(
                "xtask/src/team_sql.rs: nothing needs its exemption for `{of}` {key} any more: take it out"
            )
        }));
    }
    problems
}

/// What a source file of the adapter's does to the rows of `tables` that it should not.
fn read_source(rel: &str, text: &str, tables: &BTreeSet<String>, needed: &mut Needed) -> Vec<String> {
    let written = written(text);
    let mut problems = Vec::new();
    if rel != RUNS_MIGRATIONS {
        problems.extend(written.built.iter().map(|built| {
            format!("{rel}: `{built}` runs a query this gate cannot read: write it as a literal, or `concat!` of them")
        }));
    }
    for text in written.literals.iter().filter(|text| changes_rows(text)) {
        if let Some((sweep, _)) = SWEEPS.iter().find(|(sweep, _)| text.starts_with(sweep)) {
            needed.insert((sweep, ""));
            continue;
        }
        for changed in mutations(&tokens(text)) {
            if let Some(why) = refused(&changed, tables, needed) {
                problems.push(format!("{rel}: {} {}: {why}", changed.kind, changed.table));
            }
        }
    }
    problems
}

/// Why `changed` is refused, if it is.
fn refused(changed: &Mutation, tables: &BTreeSet<String>, needed: &mut Needed) -> Option<&'static str> {
    if changed.table == NOT_WRITTEN_HERE {
        return Some("a table named at run time: write its name in the query");
    }
    if !tables.contains(&changed.table) || changed.held.iter().any(|column| is_team(column)) {
        return None;
    }
    let held = |column: &str| changed.held.iter().any(|held| held == column);
    if let Some((table, key, _)) = BY_KEY.iter().find(|(table, key, _)| *table == changed.table && held(key))
    {
        needed.insert((table, key));
        return None;
    }
    Some(
        "without a team/team_id predicate in WHERE: scope the mutation (`WHERE … AND team = $n`, or `AND table.team = \
         EXCLUDED.team` in an upsert) so one team's id cannot mutate another's row",
    )
}

/// A cheap look before reading a string as SQL.
fn changes_rows(text: &str) -> bool {
    ["update", "delete", "conflict", "truncate", "merge"].iter().any(|verb| {
        text.as_bytes().windows(verb.len()).any(|window| window.eq_ignore_ascii_case(verb.as_bytes()))
    })
}

fn production_source(rel: &str) -> bool {
    rel.ends_with(".rs")
        && !rel.ends_with("_tests.rs")
        && !rel.contains("/tests/")
        && !rel.ends_with("/tests.rs")
        && !file_name(rel).starts_with("tests_")
}

fn file_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn collect_rs(dir: &Path) -> std::io::Result<Vec<std::path::PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(here) = stack.pop() {
        for entry in std::fs::read_dir(&here)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The tables the migrations give a `team` or `team_id` column, in the order they run; what cannot be read of them goes
/// to `problems`.
fn team_tables(root: &Path, problems: &mut Vec<String>) -> BTreeSet<String> {
    let entries = std::fs::read_dir(root.join(migrations::DIR)).into_iter().flatten().flatten();
    let mut files: Vec<_> = entries.map(|entry| entry.path()).collect();
    files.retain(|path| path.extension().is_some_and(|kind| kind == "sql"));
    files.sort();
    let mut tables = BTreeSet::new();
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        problems.extend(read_migration(&text, &mut tables).into_iter().map(|unread| {
            format!(
                "{}/{name}: {unread}: this gate cannot tell whether it has a team column",
                migrations::DIR
            )
        }));
    }
    tables
}

#[cfg(test)]
#[path = "team_sql_tests.rs"]
mod tests;
