//! What the list of migrations holds, and which of them a start of the control plane runs.

use std::time::Duration;

use super::{MIGRATIONS, Migration, apply};
use crate::Connections;
use crate::tests::{empty, run};

#[test]
fn lists_each_number_once_and_lowest_first() {
    assert!(MIGRATIONS.is_sorted_by(|(one, ..), (next, ..)| one < next));
    assert!(MIGRATIONS.iter().all(|(_, name, sql)| !name.is_empty() && !sql.trim().is_empty()));
}

#[test]
fn lists_every_migration_file() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    let listed: Vec<String> =
        MIGRATIONS.iter().map(|(version, name, _)| format!("{version:04}_{name}.sql")).collect();
    assert_eq!(listed, files, "a migration file that is not listed never runs");
}

/// Two pull requests take the numbers of their issues, and the one with the higher number may be merged first
/// (decision 0112). Each of the three would fail if it ran twice.
#[test]
fn runs_a_migration_numbered_below_one_that_ran_before_it() {
    const BETWEEN: [Migration; 2] = [
        (9_297, "edge_routes", "CREATE TABLE edge_routes (id text PRIMARY KEY)"),
        (9_299, "edge_address_said", "ALTER TABLE edge_routes ADD COLUMN said_at bigint"),
    ];
    const LATER: Migration = (9_317, "processor_kinds", "CREATE TABLE processor_kinds (id text PRIMARY KEY)");
    run(async {
        let pool = Connections::to(&empty().await).await;
        let mut connection = pool.pool().acquire().await.unwrap();
        let before = [MIGRATIONS, &[LATER]].concat();
        let all = [MIGRATIONS, &BETWEEN, &[LATER]].concat();
        for (start, migrations) in [("the first", &before), ("the next", &all), ("one more", &all)] {
            let ran = apply(&mut connection, Duration::from_secs(10), migrations).await;
            ran.unwrap_or_else(|error| panic!("{start} start: {error}"));
            let versions: Vec<i32> =
                sqlx::query_scalar("SELECT version FROM weft_migrations ORDER BY version")
                    .fetch_all(&mut *connection)
                    .await
                    .unwrap();
            let expected: Vec<i32> = migrations.iter().map(|(version, ..)| *version).collect();
            assert_eq!(versions, expected, "after {start} start");
        }
        let said: i64 = sqlx::query_scalar("SELECT count(said_at) FROM edge_routes")
            .fetch_one(&mut *connection)
            .await
            .unwrap();
        assert_eq!(said, 0);
    });
}

/// A migration removes something only as a contract step that says why (decision 0112), never by the way.
#[test]
fn removes_from_the_schema_only_in_a_contract_step() {
    for (_, name, sql) in MIGRATIONS {
        let says_why = sql.lines().any(|line| {
            line.trim_start().strip_prefix("-- contract:").is_some_and(|why| !why.trim().is_empty())
        });
        let upper = sql.to_ascii_uppercase();
        for removal in ["DROP TABLE", "DROP COLUMN", "RENAME"] {
            assert!(
                says_why || !upper.contains(removal),
                "migration {name} has {removal}: expand first, contract in a later migration that says why"
            );
        }
    }
}
