//! The control plane's stores on Postgres. One pool serves every port; each call that reads and then writes
//! does both in one transaction, holding row locks, so the guarantees the TLA+ models need (an alias
//! compare-and-set, one lease per job) are Postgres's own.

mod accounts;
mod activity;
mod api_tokens;
mod background_jobs;
mod bypass;
mod changes;
mod clouds;
mod deployments;
mod domains;
mod env;
mod firewall;
mod idempotency;
mod installations;
mod jobs;
mod logs;
mod metrics;
mod migrate;
mod pool;
mod projects;
mod servers;
mod storage;
mod uptime;

pub use changes::PgChangeFeed;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use weft_domain::Timestamp;

/// Every control-plane store, over one connection pool.
#[derive(Debug, Clone)]
pub struct PgStores {
    pool: PgPool,
}

impl PgStores {
    /// Connects and brings the schema up to date.
    pub async fn connect(url: &str) -> Result<Self, sqlx::Error> {
        let pool = PgPoolOptions::new().max_connections(10).connect(url).await?;
        migrate::migrate(&pool).await?;
        Ok(Self { pool })
    }
}

fn millis(t: Timestamp) -> i64 {
    i64::try_from(t.as_millis()).unwrap_or(i64::MAX)
}

fn timestamp(ms: i64) -> Timestamp {
    Timestamp::from_millis(u64::try_from(ms).unwrap_or(0))
}

/// A row that does not parse back into the domain: say which, rather than serve something wrong.
fn corrupt(table: &str, what: impl std::fmt::Display) -> String {
    format!("a row in `{table}` does not read back: {what}")
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db) if db.code().as_deref() == Some("23505"))
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
