use super::*;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn where_has_team(sql: &str) -> bool {
    mutations(&tokens(sql)).iter().all(|changed| changed.held.iter().any(|column| is_team(column)))
}

fn tables_with_team_column(sql: &str) -> Vec<String> {
    let mut tables = BTreeSet::new();
    assert_eq!(read_migration(sql, &mut tables), Vec::<String>::new());
    tables.into_iter().collect()
}

fn rust_string_literals(text: &str) -> Vec<String> {
    written(text).literals
}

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

/// What the gate says of a function that runs `query`, Rust as the adapter would write it.
fn judge(query: &str) -> Vec<String> {
    let tables = ["marketplace_backups", "projects", "billing"].map(str::to_owned).into();
    read_source(
        "crates/adapters/postgres/src/backups.rs",
        &format!("fn go() {{\n    {query};\n}}\n"),
        &tables,
        &mut Needed::new(),
    )
}

#[test]
fn only_a_statements_own_where_on_its_own_row_holds_it_to_a_team() {
    let unscoped = [
        // The two that were on main: another team's word took over the row (finding 7 of the review of PR #91).
        "INSERT INTO marketplace_backups (id, team, at) VALUES ($1, $2, $3) ON CONFLICT (id) DO UPDATE SET \
         team = EXCLUDED.team, at = EXCLUDED.at WHERE marketplace_backups.at <= EXCLUDED.at RETURNING id",
        "INSERT INTO marketplace_backups (id, team) VALUES ($1, $2) ON CONFLICT (id) DO UPDATE SET team = EXCLUDED.team",
        "INSERT INTO marketplace_backups (id, team) VALUES ($1, $2) ON CONFLICT ((lower(team))) DO UPDATE SET id = $1",
        "INSERT INTO marketplace_backups (id, team) VALUES ($1, $2) ON CONFLICT ON CONSTRAINT one DO UPDATE SET id = $1",
        "WITH d AS (UPDATE marketplace_backups SET bytes = 0 RETURNING id) SELECT * FROM members WHERE team = $1",
        "UPDATE marketplace_backups b SET bytes = $3 FROM projects p WHERE b.id = $1 AND p.team = $2",
        "DELETE FROM marketplace_backups b USING projects p WHERE b.id = $1 AND p.team = $2",
        "UPDATE marketplace_backups SET bytes = (SELECT sum(b) FROM usage WHERE team = $2) WHERE id = $1",
        "DELETE FROM marketplace_backups WHERE id = $1 OR team = $2",
        "DELETE FROM marketplace_backups WHERE id = $1 AND (team = $2 OR $3)",
        "DELETE FROM marketplace_backups WHERE id = $1 AND team IS NOT NULL",
        "DELETE FROM marketplace_backups WHERE id = $1 AND team <> $2",
        "DELETE FROM marketplace_backups WHERE id = $1 AND team = team",
        "DELETE FROM marketplace_backups WHERE id = $1 AND NOT (team = $2)",
        "DELETE FROM marketplace_backups WHERE id = $1 AND team = $2 IS NOT TRUE",
        "DELETE FROM marketplace_backups WHERE id = $1 AND EXISTS (SELECT 1 FROM members WHERE team = $2)",
        "DELETE FROM ONLY marketplace_backups WHERE id = $1",
        "DELETE FROM public.\\\"marketplace_backups\\\" WHERE id = $1",
        "DELETE FROM marketplace_backups WHERE id = $1; UPDATE billing SET plan = 1 WHERE team = $2",
        "MERGE INTO marketplace_backups b USING kept k ON b.id = k.id WHEN MATCHED THEN DELETE",
        "TRUNCATE TABLE kept, marketplace_backups",
    ];
    for sql in unscoped {
        assert_eq!(judge(&format!("sqlx::query(\"{sql}\")")).len(), 1, "{sql}");
    }
    let scoped = [
        "INSERT INTO marketplace_backups (id, team, at) VALUES ($1, $2, $3) ON CONFLICT (id) DO UPDATE SET \
         at = EXCLUDED.at WHERE marketplace_backups.team = EXCLUDED.team AND marketplace_backups.at <= EXCLUDED.at",
        "INSERT INTO marketplace_backups (id, team) VALUES ($1, $2) ON CONFLICT (team, id) DO UPDATE SET at = now()",
        "INSERT INTO marketplace_backups (id, team) VALUES ($1, $2) ON CONFLICT (id) DO NOTHING",
        "SELECT id FROM marketplace_backups WHERE id = $1 FOR UPDATE",
        "UPDATE marketplace_backups AS b SET at = $3 FROM kept k WHERE b.id = k.id AND b.team = $1::text",
        "DELETE FROM marketplace_backups WHERE ((id = ANY($1::text[])) AND (team = $2)) AND at BETWEEN $3 AND $4",
        "UPDATE projects SET name = $2 WHERE id = $1",
        "DELETE FROM kept WHERE id = $1",
    ];
    for sql in scoped {
        assert_eq!(judge(&format!("sqlx::query(\"{sql}\")")), Vec::<String>::new(), "{sql}");
    }
}

#[test]
fn a_query_put_together_where_the_gate_cannot_read_it_is_refused() {
    let unread = [
        r#"sqlx::query(concat!("DELETE FROM ", "marketplace_backups", " WHERE id = $1"))"#,
        r#"sqlx::query(concat!("DELETE FROM ", table!(), " WHERE team = $1"))"#,
        r#"sqlx::query(concat!("DELETE FROM marketplace_backups WHERE team = $1 ", or_any!()))"#,
        r#"let sql = format!("DELETE FROM {table} WHERE team = $1")"#,
        r#"let sql = format!("DELETE FROM marketplace_backups WHERE team = $1 AND id = $2 {}", extra)"#,
        r#"let sql = format!("DELETE FROM marketplace_backups WHERE team = $1 AND id IN ({ids})")"#,
        r#"sqlx::query(AssertSqlSafe(sql))"#,
        r#"sqlx::raw_sql(sql)"#,
        r#"QueryBuilder::new("UPDATE ")"#,
        r#"sqlx::query(include_str!("purge.sql"))"#,
    ];
    for query in unread {
        assert_eq!(judge(query).len(), 1, "{query}: {:?}", judge(query));
    }
    let read = r#"sqlx::query(concat!("UPDATE marketplace_backups SET at = $3 WHERE id = $1 ", "AND team = $2 RETURNING ", columns!()))"#;
    assert_eq!(judge(read), Vec::<String>::new());
}

#[test]
fn a_team_column_is_found_however_a_migration_gives_it() {
    for sql in [
        "CREATE TABLE backups (id TEXT PRIMARY KEY);\nALTER TABLE backups ADD COLUMN IF NOT EXISTS team TEXT;",
        "CREATE TABLE backups (\n  id TEXT PRIMARY KEY, -- a) the id\n  -- whose it is\n  team TEXT NOT NULL\n);",
        "CREATE UNLOGGED TABLE backups (id TEXT, size NUMERIC(10, 2), \"team\" TEXT);",
        "ALTER TABLE ONLY backups RENAME COLUMN owner TO team;",
        "CREATE TABLE kept (id TEXT, team TEXT);\nALTER TABLE kept RENAME TO backups;",
    ] {
        assert!(tables_with_team_column(sql).contains(&"backups".to_owned()), "{sql}");
    }
    let without = "CREATE TABLE plain (id TEXT, note TEXT, CHECK (note <> 'a, team b')); CREATE INDEX team ON plain (id);";
    assert_eq!(tables_with_team_column(without), Vec::<String>::new());
    for sql in [
        "CREATE TABLE backups AS SELECT * FROM kept;",
        "CREATE TABLE backups (LIKE kept);",
        "CREATE TABLE backups (id TEXT, LIKE kept INCLUDING ALL);",
        "CREATE TABLE backups (id TEXT) INHERITS (kept);",
    ] {
        assert_eq!(read_migration(sql, &mut BTreeSet::new()).len(), 1, "{sql}");
    }
}

#[test]
fn an_exemption_whose_statement_is_gone_is_refused() {
    let root = temp_dir("stale");
    team_migration(&root);
    write(&root, RUNS_MIGRATIONS, "");
    write(
        &root,
        "crates/adapters/postgres/src/uploads.rs",
        "fn go() { sqlx::query(\"DELETE FROM uploads WHERE project = $1\"); }",
    );
    write(
        &root,
        "crates/adapters/postgres/migrations/0001_uploads.sql",
        "CREATE TABLE uploads (id TEXT, team TEXT);",
    );
    let found = shape(&root);
    assert_eq!(found.len(), BY_KEY.len() + SWEEPS.len() - 1, "{found:?}");
    assert!(!found.iter().any(|problem| problem.contains("`uploads`")), "{found:?}");
    let _ = std::fs::remove_dir_all(&root);
}
