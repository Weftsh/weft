use super::*;
use std::path::{Path, PathBuf};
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

fn team_migration(root: &Path) {
    write(
        root,
        "crates/adapters/postgres/migrations/0099_marketplace.sql",
        "CREATE TABLE IF NOT EXISTS marketplace_backups (\n  id TEXT PRIMARY KEY,\n  team TEXT NOT NULL,\n  bytes BIGINT\n);\n",
    );
}

fn asserts_unscoped(found: &[String]) {
    assert!(found.iter().any(|p| p.contains("marketplace_backups")), "{found:?}");
}

#[test]
fn unscoped_marketplace_backup_update_fails() {
    let root = temp_dir("bad");
    team_migration(&root);
    write(
        &root,
        "crates/adapters/postgres/src/marketplace_backups.rs",
        "fn complete() {\n    let _ = sqlx::query(\"UPDATE marketplace_backups SET bytes = $2 WHERE id = $1\");\n}\n",
    );
    let found = shape(&root);
    assert_eq!(found.len(), 1, "{found:?}");
    asserts_unscoped(&found);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn team_scoped_marketplace_backup_update_passes() {
    let root = temp_dir("good");
    team_migration(&root);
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
fn create_table_if_not_exists_and_alter_if_exists() {
    let sql = "CREATE TABLE IF NOT EXISTS marketplace_backups (\n  id TEXT PRIMARY KEY,\n  team TEXT NOT NULL\n);\n\
               ALTER TABLE IF EXISTS public.\"other\" ADD COLUMN team_id TEXT;\n\
               CREATE TABLE plain (id TEXT);\n";
    let tables = tables_with_team_column(sql);
    assert!(tables.contains(&"marketplace_backups".to_owned()), "{tables:?}");
    assert!(tables.contains(&"other".to_owned()), "{tables:?}");
    assert!(!tables.iter().any(|t| t == "if"), "{tables:?}");
}

#[test]
fn where_ignores_team_in_returning() {
    assert!(where_has_team("UPDATE t SET x = 1 WHERE id = $1 AND team = $2"));
    assert!(where_has_team("DELETE FROM t WHERE team_id = $1"));
    assert!(!where_has_team("UPDATE marketplace_backups SET bytes = $2 WHERE id = $1"));
    assert!(!where_has_team("UPDATE t SET x = 1"));
    assert!(
        !where_has_team("UPDATE t SET bytes = $2 WHERE id = $1 RETURNING id, team AS owner"),
        "RETURNING must not count as a WHERE team predicate"
    );
}

#[test]
fn delete_before_later_update_word_is_still_found() {
    let root = temp_dir("del-first");
    team_migration(&root);
    write(
        &root,
        "crates/adapters/postgres/src/marketplace_backups.rs",
        "fn go() {\n    let _ = sqlx::query(\n        \"WITH d AS (DELETE FROM marketplace_backups WHERE id = $1) UPDATE projects SET name = name\"\n    );\n}\n",
    );
    let found = shape(&root);
    assert!(found.iter().any(|p| p.contains("marketplace_backups") && p.contains("DELETE")), "{found:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn char_literals_do_not_blind_sql_scanner() {
    let root = temp_dir("chars");
    team_migration(&root);
    write(
        &root,
        "crates/adapters/postgres/src/marketplace_backups.rs",
        "fn go() {\n    let c = '\"';\n    let b = b'\"';\n    let _ = sqlx::query(\"DELETE FROM marketplace_backups WHERE id = $1\");\n}\n",
    );
    let found = shape(&root);
    assert!(found.iter().any(|p| p.contains("marketplace_backups") && p.contains("DELETE")), "{found:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn comments_with_unmatched_quotes_do_not_blind_sql_scanner() {
    let root = temp_dir("comments");
    team_migration(&root);
    write(
        &root,
        "crates/adapters/postgres/src/marketplace_backups.rs",
        "fn go() {\n    // unmatched \" quote\n    /* unmatched \" quote */\n    let _ = sqlx::query(\"UPDATE marketplace_backups SET bytes = $2 WHERE id = $1\");\n}\n",
    );
    let found = shape(&root);
    assert_eq!(found.len(), 1, "{found:?}");
    asserts_unscoped(&found);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rust_string_literals_skips_noise() {
    let text = r#"
        // "UPDATE ignored WHERE id = $1"
        /* "DELETE FROM ignored WHERE id = $1" */
        let c = '"';
        let b = b'"';
        let life: &'static str = "ok";
        let q = "UPDATE marketplace_backups SET bytes = $2 WHERE id = $1";
    "#;
    let lits = rust_string_literals(text);
    assert!(lits.iter().any(|s| s.contains("marketplace_backups")), "{lits:?}");
    assert!(!lits.iter().any(|s| s.contains("UPDATE ignored")), "{lits:?}");
    assert!(!lits.iter().any(|s| s.contains("DELETE FROM ignored")), "{lits:?}");
}

#[test]
fn raw_string_unscoped_update_fails() {
    let root = temp_dir("raw");
    team_migration(&root);
    write(
        &root,
        "crates/adapters/postgres/src/marketplace_backups.rs",
        "fn go() {\n    let _ = sqlx::query(r#\"UPDATE marketplace_backups SET bytes = $2 WHERE id = $1\"#);\n    let _ = sqlx::query(br#\"DELETE FROM marketplace_backups WHERE id = $1\"#);\n}\n",
    );
    let found = shape(&root);
    assert!(found.iter().filter(|p| p.contains("marketplace_backups")).count() >= 2, "{found:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn escaped_newline_unscoped_update_fails() {
    let root = temp_dir("esc-fail");
    team_migration(&root);
    // Source file holds a Rust `\n` escape between the table name and SET.
    write(
        &root,
        "crates/adapters/postgres/src/marketplace_backups.rs",
        "fn go() {\n    let _ = sqlx::query(\"UPDATE marketplace_backups\\nSET bytes = $2 WHERE id = $1\");\n}\n",
    );
    let found = shape(&root);
    assert_eq!(found.len(), 1, "{found:?}");
    asserts_unscoped(&found);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn escaped_newline_team_scoped_update_passes() {
    let root = temp_dir("esc-pass");
    team_migration(&root);
    write(
        &root,
        "crates/adapters/postgres/src/marketplace_backups.rs",
        "fn go() {\n    let _ = sqlx::query(\"UPDATE marketplace_backups\\nSET bytes = $2\\nWHERE id = $1 AND team = $3\");\n}\n",
    );
    let found = shape(&root);
    assert!(found.is_empty(), "{found:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn cte_delete_where_stops_at_unmatched_paren() {
    let root = temp_dir("cte-paren");
    team_migration(&root);
    write(
        &root,
        "crates/adapters/postgres/src/marketplace_backups.rs",
        "fn go() {\n    let _ = sqlx::query(\n        \"WITH d AS (DELETE FROM marketplace_backups WHERE id = $1) UPDATE projects SET name = $2 WHERE id = $3 AND team = $4\"\n    );\n}\n",
    );
    let found = shape(&root);
    assert!(
        found.iter().any(|p| p.contains("marketplace_backups") && p.contains("DELETE")),
        "outer team-scoped UPDATE must not launder the CTE DELETE: {found:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn sql_comment_cannot_spoof_team_predicate() {
    let root = temp_dir("sql-comment");
    team_migration(&root);
    write(
        &root,
        "crates/adapters/postgres/src/marketplace_backups.rs",
        "fn go() {\n    let _ = sqlx::query(\n        \"UPDATE marketplace_backups SET bytes = $2 WHERE id = $1 -- AND team = $3\"\n    );\n}\n",
    );
    let found = shape(&root);
    assert_eq!(found.len(), 1, "{found:?}");
    asserts_unscoped(&found);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn sql_string_literal_cannot_spoof_team_predicate() {
    assert!(
        !where_has_team("UPDATE t SET x = 1 WHERE id = $1 AND note = 'team = 1'"),
        "a string literal must not count as a team predicate"
    );
    assert!(
        !where_has_team("UPDATE t SET x = 1 WHERE id = $1 /* team = $2 */"),
        "a block comment must not count as a team predicate"
    );
}
