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

fn tables_with_team_column(sql: &str) -> Vec<String> {
    let mut found = Vec::new();
    let lower = sql.to_ascii_lowercase();
    // CREATE TABLE name ( ... );
    let mut search = lower.as_str();
    while let Some(at) = search.find("create table") {
        let after = &search[at + "create table".len()..];
        let after = after.trim_start();
        let Some(name_end) = after.find(|c: char| c.is_whitespace() || c == '(') else {
            break;
        };
        let name = after[..name_end].trim();
        let rest = after[name_end..].trim_start();
        let Some(body) = paren_body(rest) else {
            search = &after[1..];
            continue;
        };
        if column_named_team(body) {
            found.push(name.to_owned());
        }
        search = &after[1..];
    }
    // ALTER TABLE name ADD [COLUMN] team[_id]
    let mut search = lower.as_str();
    while let Some(at) = search.find("alter table") {
        let after = &search[at + "alter table".len()..];
        let after = after.trim_start();
        let Some(name_end) = after.find(char::is_whitespace) else {
            break;
        };
        let name = after[..name_end].trim();
        let rest = &after[name_end..];
        if rest.contains("add column team")
            || rest.contains("add team")
            || rest.contains("add column team_id")
            || rest.contains("add team_id")
        {
            // Only count when the ADD is in this statement's vicinity (before next CREATE/ALTER).
            let stmt = rest.split("create table").next().unwrap_or(rest);
            let stmt = stmt.split("alter table").next().unwrap_or(stmt);
            if stmt.contains("add column team")
                || stmt.contains("add team")
                || stmt.contains("add column team_id")
                || stmt.contains("add team_id")
            {
                found.push(name.to_owned());
            }
        }
        search = &after[1..];
    }
    found
}

fn paren_body(rest: &str) -> Option<&str> {
    let start = rest.find('(')?;
    let mut depth = 0usize;
    for (i, c) in rest[start..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&rest[start + 1..start + i]);
                }
            }
            _ => {}
        }
    }
    None
}

fn column_named_team(body: &str) -> bool {
    for part in body.split(',') {
        let col = part.split_whitespace().next().unwrap_or("");
        if col == "team" || col == "team_id" {
            return true;
        }
    }
    false
}

fn where_has_team(sql: &str) -> bool {
    let lower = sql.to_ascii_lowercase();
    let Some(where_at) = lower.find(" where ") else {
        // No WHERE at all (e.g. UPDATE t SET …) is unscoped.
        return false;
    };
    let clause = &lower[where_at..];
    // team as a column predicate: `team =`, `team=$`, `AND team`, `team_id`
    clause.contains(" team ")
        || clause.contains(" team=")
        || clause.contains(".team ")
        || clause.contains(".team=")
        || clause.contains(" team_id ")
        || clause.contains(" team_id=")
        || clause.contains(".team_id ")
        || clause.contains(".team_id=")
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
            let (kind, table_start, kind_len) = if let Some(at) = rest.find("update ") {
                ("UPDATE", from + at + "update ".len(), at)
            } else if let Some(at) = rest.find("delete from ") {
                ("DELETE", from + at + "delete from ".len(), at)
            } else {
                break;
            };
            // Advance past this occurrence's start so we do not re-find it.
            let abs_kind = from + kind_len;
            let table_slice = flat.get(table_start..).unwrap_or("");
            let table = table_slice
                .split(|c: char| c.is_whitespace() || c == '(')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if table.is_empty() || table == "as" {
                from = abs_kind + 1;
                continue;
            }
            // Statement fragment from the verb through the rest of this string (or next mutation).
            let stmt_start = abs_kind;
            let stmt = flat.get(stmt_start..).unwrap_or("").to_owned();
            let next = table_start + table.len();
            out.push((stmt, kind, table));
            from = next;
        }
    }
    out
}

fn flatten_sql(lit: &str) -> String {
    lit.replace("\\n", " ").replace('\n', " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Adjacent Rust `"…"` literals joined (including `\` newline continuations between them).
fn rust_string_literals(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(&b'"') = bytes.get(i) else {
            i += 1;
            continue;
        };
        i += 1;
        let mut buf = String::new();
        loop {
            while i < bytes.len() {
                let Some(&c) = bytes.get(i) else {
                    break;
                };
                if c == b'\\'
                    && let Some(&next) = bytes.get(i + 1)
                {
                    buf.push(next as char);
                    i += 2;
                    continue;
                }
                if c == b'"' {
                    i += 1;
                    break;
                }
                buf.push(c as char);
                i += 1;
            }
            // Skip whitespace / line continuations to a following string literal.
            let mut j = i;
            while let Some(&c) = bytes.get(j) {
                match c {
                    b' ' | b'\t' | b'\n' | b'\r' => j += 1,
                    b'\\' if bytes.get(j + 1) == Some(&b'\n') => j += 2,
                    _ => break,
                }
            }
            if bytes.get(j) == Some(&b'"') {
                i = j + 1;
                continue;
            }
            out.push(buf);
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "xtask-team-sql-{label}-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn unscoped_marketplace_backup_update_fails() {
        let root = temp_dir("bad");
        write(
            &root,
            "crates/adapters/postgres/migrations/0099_marketplace.sql",
            "CREATE TABLE marketplace_backups (\n  id TEXT PRIMARY KEY,\n  team TEXT NOT NULL,\n  bytes BIGINT\n);\n",
        );
        write(
            &root,
            "crates/adapters/postgres/src/marketplace_backups.rs",
            "fn complete() {\n    let _ = sqlx::query(\"UPDATE marketplace_backups SET bytes = $2 WHERE id = $1\");\n}\n",
        );
        let found = shape(&root);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("marketplace_backups"), "{found:?}");
        assert!(found[0].contains("team"), "{found:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn team_scoped_marketplace_backup_update_passes() {
        let root = temp_dir("good");
        write(
            &root,
            "crates/adapters/postgres/migrations/0099_marketplace.sql",
            "CREATE TABLE marketplace_backups (\n  id TEXT PRIMARY KEY,\n  team TEXT NOT NULL,\n  bytes BIGINT\n);\n",
        );
        write(
            &root,
            "crates/adapters/postgres/src/marketplace_backups.rs",
            "fn complete() {\n    let _ = sqlx::query(\n        \"UPDATE marketplace_backups SET bytes = $3 WHERE id = $1 AND team = $2\"\n    );\n}\n",
        );
        let found = shape(&root);
        assert!(found.is_empty(), "{found:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_team_column_from_create_table() {
        let sql = "CREATE TABLE marketplace_backups (\n  id TEXT PRIMARY KEY,\n  team TEXT NOT NULL\n);\n\
                   CREATE TABLE other (id TEXT);\n";
        let tables = tables_with_team_column(sql);
        assert_eq!(tables, vec!["marketplace_backups".to_owned()]);
    }

    #[test]
    fn where_detects_team_predicate() {
        assert!(where_has_team("UPDATE t SET x = 1 WHERE id = $1 AND team = $2"));
        assert!(where_has_team("DELETE FROM t WHERE team_id = $1"));
        assert!(!where_has_team("UPDATE marketplace_backups SET bytes = $2 WHERE id = $1"));
        assert!(!where_has_team("UPDATE t SET x = 1"));
    }
}
