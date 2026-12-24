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
mod deployments_removed;
mod deployments_row;
mod disk_writes;
mod domains;
mod edges;
mod env;
mod firewall;
mod gathered;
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
mod project_list;
mod project_scopes;
mod projects;
mod projects_fields;
mod referrals;
mod rollouts;
mod room;
mod rows;
mod sealed;
mod server_cap;
mod server_list;
mod server_rows;
mod servers;
mod share_links;
mod shares;
mod spreads;
mod ssh_installs;
mod storage;
mod stripe_events;
mod tells;
mod trouble;
mod uploads;
mod uptime;
mod webhook_outbox;
mod webhooks;

use std::time::Duration;

pub use changes::PgChangeFeed;
pub use locks::PgLock;
pub use project_deletion::Deletion;
pub use project_list::ProjectList;
use rows::readable;
pub use server_list::ServerList;
pub use shares::Shares;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
pub use trouble::Trouble;
use weft_domain::Timestamp;

/// Every control-plane store, over one connection pool.
#[derive(Debug, Clone)]
pub struct PgStores {
    pool: PgPool,
    locks: locks::Locks,
    /// The same, for deploys to go live under.
    deploy_locks: locks::Locks,
    shares: Shares,
}

/// How long the pool waits, and keeps a connection.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Times {
    /// How long a call waits for a connection of the pool, and for a lock another call holds in Postgres, before it is
    /// refused: a request that cannot be answered says so while its caller still waits.
    gives_up: Duration,
    /// How old a connection grows before another is opened in its place.
    lives: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self { gives_up: Duration::from_secs(10), lives: Duration::from_secs(30 * 60) }
    }
}

impl PgStores {
    /// Connects and brings the schema up to date, opening as many connections as [`Shares::default`] has.
    pub async fn connect(url: &str) -> Result<Self, sqlx::Error> {
        Self::connect_sharing(url, Shares::default()).await
    }

    /// Connects and brings the schema up to date, opening no more connections than `shares` has, the ones teams' locks
    /// are held on among them (`locks`).
    pub async fn connect_sharing(url: &str, shares: Shares) -> Result<Self, sqlx::Error> {
        Self::connect_timed(url, shares, Times::default()).await
    }

    /// How its connections are shared.
    #[must_use]
    pub fn shares(&self) -> Shares {
        self.shares
    }

    pub(crate) async fn connect_timed(url: &str, shares: Shares, times: Times) -> Result<Self, sqlx::Error> {
        let options = PgPoolOptions::new()
            .max_connections(shares.all())
            .acquire_timeout(times.gives_up)
            .max_lifetime(times.lives);
        // Set once connected, not as it connects: poolers in front of a database refuse start-up settings.
        let options = options.after_connect(move |connection, _| {
            Box::pin(async move {
                sqlx::query("SELECT set_config('lock_timeout', $1, false)")
                    .bind(times.gives_up.as_millis().to_string())
                    .execute(connection)
                    .await
                    .map(|_| ())
            })
        });
        let pool = options.connect(url).await?;
        migrate::migrate(&pool).await?;
        let (locks, deploy_locks) = locks::Locks::sharing(&pool, shares);
        Ok(Self { pool, locks, deploy_locks, shares })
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
#[path = "tests_connections.rs"]
mod tests_connections;
#[cfg(test)]
#[path = "tests_jobs_beside.rs"]
mod tests_jobs_beside;
