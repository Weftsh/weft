//! The control plane's stores on Postgres. One pool serves every port; each call that reads and then writes
//! does both in one transaction, holding row locks, so the guarantees the TLA+ models need (an alias
//! compare-and-set, one lease per job) are Postgres's own.

mod abuse;
mod accounts;
mod activity;
mod alerts;
mod allowances;
mod api_tokens;
mod app_keys;
mod app_states;
mod background_jobs;
mod billing;
mod bypass;
mod challenges;
mod changes;
mod clouds;
mod deployments;
mod disk_writes;
mod domains;
mod edges;
mod env;
mod firewall;
mod idempotency;
mod install_keys;
mod installations;
mod jobs;
mod keyed;
mod logs;
mod metrics;
mod migrate;
mod moves;
mod networks;
mod pool;
mod projects;
mod rollouts;
mod sealed;
mod server_rows;
mod servers;
mod share_links;
mod spreads;
mod storage;
mod uploads;
mod uptime;

pub use billing::PgBillingLock;
pub use changes::PgChangeFeed;
pub use edges::PgEdgeLock;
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
/// A deployment's or build's environment as kept (decision 0065): null for one a control plane from before
/// the decision wrote, which meant production's for `main` alone.
fn environment(kept: Option<&str>, branch: &str) -> Result<weft_domain::EnvTarget, String> {
    match kept {
        Some(text) => weft_domain::EnvTarget::parse(text).map_err(|e| e.to_string()),
        None => Ok(weft_domain::EnvTarget::for_branch(branch, weft_domain::DEFAULT_PRODUCTION_BRANCH)),
    }
}

fn corrupt(table: &str, what: impl std::fmt::Display) -> String {
    format!("a row in `{table}` does not read back: {what}")
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db) if db.code().as_deref() == Some("23505"))
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
