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
mod deployments_row;
mod disk_writes;
mod domains;
mod edges;
mod env;
mod firewall;
mod hygiene;
mod idempotency;
mod install_keys;
mod installations;
mod invitations;
mod job_inserts;
mod jobs;
mod keyed;
mod locks;
mod logs;
mod marketplace;
mod marketplace_backups;
mod marketplace_links;
mod marketplace_work;
mod members;
mod metrics;
mod migrate;
mod moves;
mod networks;
mod pool;
mod project_deletion;
mod project_scopes;
mod projects;
mod projects_fields;
mod referrals;
mod rollouts;
mod rows;
mod sealed;
mod server_cap;
mod server_rows;
mod servers;
mod share_links;
mod spreads;
mod storage;
mod tells;
mod uploads;
mod uptime;
mod webhook_outbox;
mod webhooks;

use std::time::Duration;

pub use changes::PgChangeFeed;
pub use locks::{MOST_DEPLOY_LOCKS, MOST_LOCKS, PgLock};
pub use project_deletion::Deletion;
use rows::readable;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use weft_domain::Timestamp;

/// Every control-plane store, over one connection pool.
#[derive(Debug, Clone)]
pub struct PgStores {
    pool: PgPool,
    locks: locks::Locks,
    /// The same, for deploys to go live under.
    deploy_locks: locks::Locks,
}

/// How long a call waits for a connection of the pool, and for a lock another call holds in Postgres, before it is
/// refused: a request that cannot be answered says so while its caller still waits.
const GIVES_UP: Duration = Duration::from_secs(10);

impl PgStores {
    /// How many connections the pool opens at most when nothing says otherwise.
    pub const DEFAULT_MAX_CONNECTIONS: u32 = 10;

    /// Connects and brings the schema up to date, with a pool of at most
    /// [`DEFAULT_MAX_CONNECTIONS`](Self::DEFAULT_MAX_CONNECTIONS) connections.
    pub async fn connect(url: &str) -> Result<Self, sqlx::Error> {
        Self::connect_with_max_connections(url, Self::DEFAULT_MAX_CONNECTIONS).await
    }

    /// Connects and brings the schema up to date, with a pool of at most `max_connections` connections, and up to
    /// [`MOST_LOCKS`] and [`MOST_DEPLOY_LOCKS`] more while teams' locks are held (`locks`).
    pub async fn connect_with_max_connections(url: &str, max_connections: u32) -> Result<Self, sqlx::Error> {
        let options = PgPoolOptions::new().max_connections(max_connections).acquire_timeout(GIVES_UP);
        // Set once connected, not as it connects: poolers in front of a database refuse start-up settings.
        let options = options.after_connect(|connection, _| {
            Box::pin(async move {
                sqlx::query("SELECT set_config('lock_timeout', $1, false)")
                    .bind(GIVES_UP.as_millis().to_string())
                    .execute(connection)
                    .await
                    .map(|_| ())
            })
        });
        let pool = options.connect(url).await?;
        migrate::migrate(&pool).await?;
        let locks = locks::Locks::beside(&pool);
        Ok(Self { deploy_locks: locks.for_deploys(&pool), locks, pool })
    }
}

fn millis(t: Timestamp) -> i64 {
    i64::try_from(t.as_millis()).unwrap_or(i64::MAX)
}

fn timestamp(ms: i64) -> Timestamp {
    Timestamp::from_millis(u64::try_from(ms).unwrap_or(0))
}

/// A deployment's or build's environment as kept (decision 0065): null for one a control plane from before
/// the decision wrote, which meant production's for `main` alone.
fn environment(kept: Option<&str>, branch: &str) -> Result<weft_domain::EnvTarget, String> {
    match kept {
        Some(text) => weft_domain::EnvTarget::parse(text).map_err(|e| e.to_string()),
        None => Ok(weft_domain::EnvTarget::for_branch(branch, weft_domain::DEFAULT_PRODUCTION_BRANCH)),
    }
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

#[cfg(test)]
#[path = "tests_unreadable.rs"]
mod tests_unreadable;

#[cfg(test)]
mod pool_tests {
    use std::sync::Arc;
    use std::time::Duration;

    use weft_ports::ChangeFeed;

    use super::*;

    /// A fresh database's address, made on the test Postgres.
    async fn fresh_url() -> String {
        let (stores, ()) = tests::fresh().await;
        tests::database_url(&stores)
    }

    #[test]
    fn opens_ten_connections_at_most_unless_told_otherwise() {
        tests::run(async {
            let url = fresh_url().await;
            let stores = PgStores::connect(&url).await.unwrap();
            assert_eq!(stores.pool.options().get_max_connections(), 10);
            let stores = PgStores::connect_with_max_connections(&url, 6).await.unwrap();
            assert_eq!(stores.pool.options().get_max_connections(), 6);
        });
    }

    /// Why the control plane refuses `WEFT_DATABASE_MAX_CONNECTIONS` below 2: listening for changes holds one
    /// connection of the pool for the life of the process, so a pool of one never answers a query.
    #[test]
    fn listening_for_changes_holds_one_connection_of_the_pool() {
        tests::run(async {
            let url = fresh_url().await;
            let stores = PgStores::connect_with_max_connections(&url, 2).await.unwrap();
            let _listening = stores.change_feed().listen(Arc::new(|_| {})).await.unwrap();
            let one: (i32,) = sqlx::query_as("SELECT 1").fetch_one(&stores.pool).await.unwrap();
            assert_eq!(one.0, 1);
            assert_eq!(stores.pool.size(), 2, "listening holds one connection, the query opened the other");

            let stores = PgStores::connect_with_max_connections(&url, 1).await.unwrap();
            let _listening = stores.change_feed().listen(Arc::new(|_| {})).await.unwrap();
            let query = sqlx::query("SELECT 1").execute(&stores.pool);
            assert!(
                tokio::time::timeout(Duration::from_secs(2), query).await.is_err(),
                "a pool of one answered"
            );
        });
    }
}
