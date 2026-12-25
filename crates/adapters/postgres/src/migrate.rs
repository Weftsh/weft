//! Forward-only migrations, embedded in the binary. A start applies those the database does not have, lowest number
//! first: one may be merged after another with a higher number (decision 0112). Several control-plane instances
//! starting at once take turns on an advisory lock, so each migration runs exactly once.

use std::time::Duration;

use sqlx::{Connection, PgConnection};

use crate::connections::answered;

/// Its number, its name and its SQL.
type Migration = (i32, &'static str, &'static str);

/// Every migration, lowest number first: `build.rs` makes the list from the files in `migrations/`.
const MIGRATIONS: &[Migration] = include!(concat!(env!("OUT_DIR"), "/migrations.rs"));

/// An arbitrary, fixed key for `pg_advisory_xact_lock`: "weft" in ASCII.
const LOCK: i64 = 0x7765_6674;

#[cfg(test)]
pub(crate) const COUNT: usize = MIGRATIONS.len();

/// Over `connection`, which has `within` to begin.
pub(crate) async fn migrate(connection: &mut PgConnection, within: Duration) -> Result<(), sqlx::Error> {
    apply(connection, within, MIGRATIONS).await
}

/// The schema of the migrations numbered below `name`, for a test of what that migration makes of rows from then.
#[cfg(test)]
pub(crate) async fn migrate_before(pool: &crate::Connections, name: &str) {
    let at = MIGRATIONS.iter().position(|(_, named, _)| *named == name).unwrap();
    migrate_first(pool, at).await;
}

/// The schema after the first `many` migrations.
#[cfg(test)]
pub(crate) async fn migrate_first(pool: &crate::Connections, many: usize) {
    let mut connection = pool.pool().acquire().await.unwrap();
    apply(&mut connection, Duration::from_secs(10), &MIGRATIONS[..many]).await.unwrap();
}

async fn apply(
    connection: &mut PgConnection,
    within: Duration,
    migrations: &[Migration],
) -> Result<(), sqlx::Error> {
    let mut tx = answered(within, connection.begin()).await?;
    // Another control plane's migrations may take longer than a request waits for a lock.
    sqlx::query("SET LOCAL lock_timeout = 0").execute(&mut *tx).await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(LOCK).execute(&mut *tx).await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS weft_migrations (version integer PRIMARY KEY, name text NOT NULL, \
         applied_at timestamptz NOT NULL DEFAULT now())",
    )
    .execute(&mut *tx)
    .await?;
    let applied: Vec<i32> =
        sqlx::query_scalar("SELECT version FROM weft_migrations").fetch_all(&mut *tx).await?;
    for (version, name, sql) in migrations.iter().filter(|(v, _, _)| !applied.contains(v)) {
        // Our own migrations, compiled into the binary: nothing from outside reaches this string.
        // nosemgrep: sql-built-at-run-time
        sqlx::raw_sql(sqlx::AssertSqlSafe(*sql)).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO weft_migrations (version, name) VALUES ($1, $2)")
            .bind(version)
            .bind(name)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

#[cfg(test)]
#[path = "ends_tests.rs"]
mod ends_tests;

#[cfg(test)]
#[path = "migrate_tests.rs"]
mod tests;
