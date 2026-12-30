//! The control plane's stores on Postgres. One pool serves every port; each call that reads and then writes
//! does both in one transaction, holding row locks, so the guarantees the TLA+ models need (an alias
//! compare-and-set, one lease per job) are Postgres's own.

mod abuse;
mod accounts;
mod activity;
mod alerts;
mod allowances;
mod analytics_key;
mod api_tokens;
mod app_keys;
mod app_states;
mod background_jobs;
mod billing;
mod bucket_passes;
mod bypass;
mod challenges;
mod changes;
mod clouds;
mod clouds_told;
mod connections;
mod deleted_branches;
mod delivery_look;
mod deployments;
mod deployments_history;
mod deployments_live;
mod deployments_named;
mod deployments_removed;
mod deployments_row;
mod deployments_standing;
mod disk_writes;
mod domains;
mod door;
mod edges;
mod env;
mod failover_unread;
mod figures;
mod firewall;
mod gathered;
mod hygiene;
mod idempotency;
mod install_keys;
mod installations;
mod invitations;
mod job_details;
mod job_inserts;
mod jobs;
mod keyed;
mod locks;
mod logs;
mod marketplace;
mod marketplace_backups;
mod marketplace_gone;
mod marketplace_links;
mod marketplace_list;
mod marketplace_placing;
mod marketplace_schedule;
mod marketplace_work;
mod members;
mod metrics;
mod migrate;
mod moves;
mod networks;
mod places;
mod pool;
mod prepared;
mod prepared_at_rest;
mod project_deletion;
mod project_deploy_paths;
mod project_deployments;
mod project_key;
mod project_list;
mod project_metrics;
mod project_scopes;
mod project_stops;
mod projects;
mod projects_fields;
mod published_names;
mod referrals;
mod rollouts;
mod room;
mod routing_look;
mod routing_openers;
mod routing_places;
mod routing_serving;
mod rows;
mod sealed;
mod server_cap;
mod server_lines;
mod server_list;
mod server_rows;
mod servers;
mod share_links;
mod shares;
mod spreads;
mod spreads_told;
mod ssh_installs;
mod stand;
mod storage;
mod stripe_events;
mod tells;
mod trouble;
mod uploads;
mod uptime;
mod uptime_unchanged;
mod webhook_outbox;
mod webhooks;

use std::sync::Arc;
use std::time::Duration;

pub use changes::PgChangeFeed;
pub use connections::on_one_connection;
use connections::{Connections, answered, asks_first, gives_back_in_time, ping_within};
pub use delivery_look::DeliveryLook;
pub use job_details::JobDetails;
pub use locks::PgLock;
pub use marketplace_list::MarketplaceList;
pub use places::{Places, go_first_once, have_a_place, in_places, let_go, without_a_place};
pub use project_deletion::Deletion;
pub use project_deployments::ProjectDeployments;
pub use project_key::ProjectKey;
pub use project_list::ProjectList;
pub use project_metrics::ProjectMetrics;
pub use routing_look::{QueueLook, RoutingRead, RoutingSince};
pub use routing_openers::RoutingOpeners;
pub use routing_places::RoutingPlaces;
pub use routing_serving::{RoutingServices, RoutingServing};
use rows::readable;
pub use server_list::ServerList;
pub use shares::Shares;
use sqlx::Connection;
use sqlx::postgres::PgPoolOptions;
use tokio::sync::watch;
use tokio::task::JoinSet;
pub use trouble::Trouble;
use weft_domain::Timestamp;

/// Every control-plane store, over one connection pool.
#[derive(Debug, Clone)]
pub struct PgStores {
    pool: Connections,
    locks: locks::Locks,
    /// The same, for deploys to go live under.
    deploy_locks: locks::Locks,
    shares: Shares,
    /// What opens the connections that are kept and replaces the old ones, for as long as these stores are there.
    _keeps: Arc<JoinSet<()>>,
    /// What prepares statements on idle connections, once `prepares_at_rest` started it, for as long.
    _prepares: Arc<JoinSet<()>>,
    /// How many statements each connection keeps, and how long it lives.
    keeps: usize,
    lives: Duration,
}

/// How long the pool waits, and keeps a connection.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Times {
    /// How long a call waits for a connection of the pool, and for a lock another call holds in Postgres, before it is
    /// refused: a request that cannot be answered says so while its caller still waits.
    gives_up: Duration,
    /// How old a connection grows before it is closed as it is given back, by a caller or by `prepared::look_after`.
    lives: Duration,
    /// How long after its last use a connection is handed out without being asked whether it is still there.
    trusted: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            gives_up: Duration::from_secs(10),
            lives: Duration::from_secs(30 * 60),
            trusted: Duration::from_secs(30),
        }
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

    /// Has connections that nobody uses prepare what a deploy waits for (decision 0268), from now on. Not part of
    /// connecting, so that whoever counts what stores of their own ask the database counts their own calls alone.
    #[must_use]
    pub fn prepares_at_rest(mut self) -> Self {
        let mut prepares = JoinSet::new();
        prepares.spawn(prepared_at_rest::look_after(self.pool.clone(), self.keeps, self.lives / 60));
        self._prepares = Arc::new(prepares);
        self
    }

    /// How its connections are shared.
    #[must_use]
    pub fn shares(&self) -> Shares {
        self.shares
    }

    pub(crate) async fn connect_timed(url: &str, shares: Shares, times: Times) -> Result<Self, sqlx::Error> {
        // The pool's own passes over its idle connections are off: each would start `idle_for` again without a word from
        // the connection (decision 0244). So `idle_for` runs from when a caller gave it back, or it was opened.
        let within = ping_within(times.gives_up);
        let (to, keeps_statements) = prepared_at_rest::options(url)?;
        let options = PgPoolOptions::new()
            .max_connections(shares.all())
            .min_connections(shares.kept())
            .acquire_timeout(times.gives_up)
            .max_lifetime(None)
            .idle_timeout(None)
            .test_before_acquire(false)
            .before_acquire(move |connection, was| {
                Box::pin(async move {
                    if was.idle_for > times.trusted || asks_first() {
                        // One whose other end is gone without a word never answers: its caller still has time for another.
                        answered(within, connection.ping()).await?;
                    }
                    Ok(true)
                })
            })
            .after_release(move |connection, was| {
                Box::pin(async move {
                    // sqlx asks too, right after, and without a limit: a silent one would keep its place in the pool.
                    if !gives_back_in_time() {
                        answered(within, connection.ping()).await?;
                    }
                    if was.age > times.lives {
                        return Ok(false);
                    }
                    answered(within, prepared::again(connection, keeps_statements)).await?;
                    Ok(true)
                })
            });
        // Every connection but the one that migrates waits for the schema its statements are prepared against.
        let (migrated, schema) = watch::channel(false);
        let options = options.after_connect(move |connection, _| {
            let mut schema = schema.clone();
            Box::pin(async move {
                // Where it never comes, the start failed, and nobody is handed this connection.
                if prepared::migrates() || schema.wait_for(|there| *there).await.is_err() {
                    return Ok(());
                }
                prepared::open(connection, times.gives_up).await
            })
        });
        // One connection is enough to start with. The others that are kept are opened while it migrates, and ready right
        // after. Never before it is there: where the database allows few, they would have them all and wait for it.
        let pool = options.connect_lazy_with(to);
        let mut first = prepared::MIGRATES.scope((), pool.acquire()).await?;
        let mut keeps = prepared::beside(&pool, shares.kept().saturating_sub(1));
        migrate::migrate(&mut first, times.gives_up).await?;
        migrated.send_replace(true);
        prepared::open(&mut first, times.gives_up).await?;
        // Now and not in a task of its own, as dropping it would: the first call finds it there.
        first.return_to_pool().await;
        keeps.spawn(prepared::look_after(pool.clone(), times.lives));
        let pool = Connections::new(pool, times.gives_up);
        let (locks, deploy_locks) = locks::Locks::sharing(&pool, shares);
        Ok(Self {
            pool,
            locks,
            deploy_locks,
            shares,
            _keeps: Arc::new(keeps),
            _prepares: Arc::default(),
            keeps: keeps_statements,
            lives: times.lives,
        })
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
#[path = "tests_idle_connections.rs"]
mod tests_idle_connections;
#[cfg(test)]
#[path = "tests_jobs_beside.rs"]
mod tests_jobs_beside;
#[cfg(test)]
#[path = "tests_prepared.rs"]
mod tests_prepared;
#[cfg(test)]
#[path = "tests_prepared_at_rest.rs"]
mod tests_prepared_at_rest;
#[cfg(test)]
#[path = "tests_silent_connections.rs"]
mod tests_silent_connections;
#[cfg(test)]
#[path = "tests_slow_archives.rs"]
mod tests_slow_archives;
#[cfg(test)]
#[path = "tests_uptime.rs"]
mod tests_uptime;
#[cfg(test)]
#[path = "tests_waiting.rs"]
mod tests_waiting;
