//! Static gate: `UPDATE` / `DELETE FROM` on Postgres tables that have a `team` (or `team_id`) column
//! must mention that column in their `WHERE` clause. Unscoped mutations by id alone are cross-tenant
//! IDOR risks (PR #81: `UPDATE marketplace_backups … WHERE id = $1`).
//!
//! Tables already on `main` that mutate by a globally unique resource id (or a project/server key the
//! application resolved under the caller's team) are listed in [`ALLOWED_WITHOUT_TEAM`]. Prefer adding
//! `AND team = $n` for new tables instead of growing that list.

use std::collections::BTreeSet;
use std::path::Path;

use crate::migrations;

#[path = "team_sql_parse.rs"]
mod parse;
#[path = "team_sql_rust.rs"]
mod rust;

use parse::{tables_with_team_column, take_sql_name, where_has_team};
use rust::rust_string_literals;

/// Team-column tables whose production mutations may omit `team` / `team_id` in WHERE today, each with why.
/// Do not add a new multi-tenant table here: scope its UPDATE/DELETE by team instead.
const ALLOWED_WITHOUT_TEAM: &[(&str, &str)] = &[
    ("abuse_reports", "keyed by project or report id after a team-scoped lookup"),
    ("alert_addresses", "confirm/token updates key by address after a team-scoped list/get"),
    ("alerts", "delivery loop claims by id under a lease; rows are created under a team"),
    ("allowance_taken", "slot return by unique allowance id issued under the team"),
    ("background_jobs", "job id is globally unique; prune is a system sweep of terminal rows"),
    ("github_installations", "installation id is GitHub's globally unique id"),
    ("moves", "move id is globally unique; cancel also keys by project + environment + server"),
    ("network_projects", "project-cascade delete after the project row is team-checked"),
    ("projects", "project ids are globally unique; callers load the project under the team first"),
    ("server_connections", "server id is globally unique; reseal compares ciphertext"),
    ("servers", "server ids are globally unique; standing changes run after a team-aware lock"),
    ("spreads", "keyed by project+server or by server during failover/drain"),
    ("uploads", "project-cascade delete after the project row is team-checked"),
];

/// Finds unscoped UPDATE/DELETE on team tables in the Postgres adapter's production sources.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let tables = team_tables(root);
    if tables.is_empty() {
        return Vec::new();
    }
    let allowed: BTreeSet<&str> = ALLOWED_WITHOUT_TEAM.iter().map(|(table, _)| *table).collect();
    let dir = root.join("crates/adapters/postgres/src");
    let files = match collect_rs(&dir) {
        Ok(files) => files,
        Err(error) => return vec![format!("crates/adapters/postgres/src cannot be read: {error}")],
    };
    let mut problems = Vec::new();
    for path in files {
        let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        if !production_source(&rel) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (sql, kind, table) in mutations(&text) {
            if !tables.contains(table.as_str()) {
                continue;
            }
            if where_has_team(&sql) {
                continue;
            }
            if allowed.contains(table.as_str()) {
                continue;
            }
            problems.push(format!(
                "{rel}: {kind} {table} without a team/team_id predicate in WHERE: scope the mutation \
                 (`WHERE … AND team = $n`) so one team's id cannot mutate another's row"
            ));
        }
    }
    problems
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

/// Tables that declare a `team` or `team_id` column in a CREATE TABLE or ADD COLUMN migration.
pub(crate) fn team_tables(root: &Path) -> BTreeSet<String> {
    let dir = root.join(migrations::DIR);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return BTreeSet::new();
    };
    let mut tables = BTreeSet::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".sql") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        for table in tables_with_team_column(&text) {
            tables.insert(table);
        }
    }
    tables
}

/// SQL string literals in `text` that are UPDATE/DELETE mutations, with kind and table.
fn mutations(text: &str) -> Vec<(String, &'static str, String)> {
    let mut out = Vec::new();
    for lit in rust_string_literals(text) {
        let flat = flatten_sql(&lit);
        let lower = flat.to_ascii_lowercase();
        let mut from = 0usize;
        while from < lower.len() {
            let rest = &lower[from..];
            let upd = rest.find("update ");
            let del = rest.find("delete from ");
            let (kind, at, verb_len) = match (upd, del) {
                (Some(u), Some(d)) if d < u => ("DELETE", d, "delete from ".len()),
                (Some(u), _) => ("UPDATE", u, "update ".len()),
                (None, Some(d)) => ("DELETE", d, "delete from ".len()),
                (None, None) => break,
            };
            let abs_kind = from + at;
            let table_start = abs_kind + verb_len;
            let table_slice = flat.get(table_start..).unwrap_or("");
            let table = take_sql_name(&table_slice.to_ascii_lowercase())
                .map(|(name, _)| name)
                .unwrap_or_default();
            if table.is_empty() || table == "as" || table == "only" {
                from = abs_kind + 1;
                continue;
            }
            let stmt = flat.get(abs_kind..).unwrap_or("").to_owned();
            out.push((stmt, kind, table));
            from = table_start + 1;
        }
    }
    out
}

fn flatten_sql(lit: &str) -> String {
    lit.replace("\\n", " ").replace('\n', " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
#[path = "team_sql_tests.rs"]
mod tests;
