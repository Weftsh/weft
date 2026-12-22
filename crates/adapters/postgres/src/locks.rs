//! A team's lock held while another service is asked: its edge while a cloud moves an address (decision 0086), its
//! billing while Stripe is (decision 0087). Its holder asks the stores for connections of their own meanwhile, so the
//! connection the lock is held on is never one of theirs: were it, enough requests waiting for one team's lock would
//! take every connection there is, the holder would wait for one of them, and every team would wait on both. And of
//! those waiting for the same lock in this process, one alone waits in Postgres, so a team never takes the locks'
//! connections from the others either.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::{Mutex as Turn, OwnedMutexGuard};

/// The most teams this control plane holds a lock of at once. The looks at the teams' edges may take nine of them, for as
/// long as a provider does not answer (`edge.rs` of the control plane is held to leaving some); the rest are for people.
pub const MOST_LOCKS: u32 = 16;
/// The most teams' billing locks held at once for a deploy to go live under, beside those. Their holders ask Postgres
/// alone and are done in milliseconds, so a few are enough, and they are apart from the rest so that no number of
/// checkouts that wait for Stripe keeps a finished deploy from going live.
pub const MOST_DEPLOY_LOCKS: u32 = 4;
/// How long one who wants a team's lock waits for it in all: for its turn here, for a connection, and for the lock
/// itself, which another control plane may hold.
const WAITS: Duration = Duration::from_secs(20);

/// Why a lock was not had.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NotHad {
    /// As many wait for it as may, or this one waited as long as it may.
    Busy,
    Failed(String),
}

/// A team's lock, given back by `give_back`, or once it is dropped.
pub struct PgLock {
    tx: Transaction<'static, Postgres>,
    _turn: OwnedMutexGuard<()>,
}

impl std::fmt::Debug for PgLock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PgLock").finish_non_exhaustive()
    }
}

impl PgLock {
    /// A rollback that cannot be sent leaves the connection to be closed, which lets go of the lock as well: there is
    /// nothing to tell.
    pub(crate) async fn give_back(self) {
        let _ = self.tx.rollback().await;
    }
}

/// The locks this control plane holds, over connections of their own.
#[derive(Debug, Clone)]
pub(crate) struct Locks {
    pool: PgPool,
    turns: Arc<Mutex<HashMap<String, Weak<Turn<()>>>>>,
}

impl Locks {
    /// Locks in the database `stores` reaches. It connects only as a lock is taken.
    pub(crate) fn beside(stores: &PgPool) -> Self {
        Self { pool: connections(stores, MOST_LOCKS), turns: Arc::default() }
    }

    /// The same locks, over connections of a deploy's own.
    pub(crate) fn for_deploys(&self, stores: &PgPool) -> Self {
        Self { pool: connections(stores, MOST_DEPLOY_LOCKS), turns: Arc::clone(&self.turns) }
    }

    /// Takes the lock named `name`, which every control plane on this database knows by it, waiting while another
    /// holds it; or says why it could not.
    pub(crate) async fn take(&self, name: &str) -> Result<PgLock, String> {
        self.take_among(name, usize::MAX, WAITS).await.map_err(|not_had| match not_had {
            NotHad::Busy => format!("another change is still being made ({name}): try again in a moment"),
            NotHad::Failed(why) => why,
        })
    }

    /// `take` for a lock so many may wait for at once, `most_waiting`, and none longer than `within`: past either it is
    /// `Busy`, at once where too many wait already.
    pub(crate) async fn take_among(
        &self,
        name: &str,
        most_waiting: usize,
        within: Duration,
    ) -> Result<PgLock, NotHad> {
        let until = tokio::time::Instant::now() + within;
        let failed = |error: sqlx::Error| NotHad::Failed(error.to_string());
        let turn = self.turn(name, most_waiting).ok_or(NotHad::Busy)?;
        let turn = tokio::time::timeout_at(until, turn.lock_owned()).await.map_err(|_| NotHad::Busy)?;
        let begun = tokio::time::timeout_at(until, self.pool.begin()).await.map_err(|_| NotHad::Busy)?;
        let mut tx = begun.map_err(failed)?;
        // Postgres gives up waiting by itself, so the connection is free again as whoever asked is told: 0 would be to
        // wait for ever.
        let left = until.saturating_duration_since(tokio::time::Instant::now()).as_millis().max(1);
        sqlx::query("SELECT set_config('lock_timeout', $1, true)")
            .bind(left.to_string())
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(name)
            .execute(&mut *tx)
            .await
            .map_err(|error| if ran_out(&error) { NotHad::Busy } else { failed(error) })?;
        Ok(PgLock { tx, _turn: turn })
    }

    /// The turn of those here who want `name`, none when `most_waiting` wait for it beside the one that has it; names
    /// nobody wants any more are forgotten.
    fn turn(&self, name: &str, most_waiting: usize) -> Option<Arc<Turn<()>>> {
        let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
        turns.retain(|_, turn| turn.strong_count() > 0);
        if let Some(turn) = turns.get(name).and_then(Weak::upgrade) {
            // Each holds it once: the one that has it, those that wait, and this one.
            return (Arc::strong_count(&turn) <= most_waiting.saturating_add(1)).then_some(turn);
        }
        let turn = Arc::new(Turn::new(()));
        turns.insert(name.to_owned(), Arc::downgrade(&turn));
        Some(turn)
    }
}

/// At most `most` connections to the database `stores` reaches, each made as it is needed.
fn connections(stores: &PgPool, most: u32) -> PgPool {
    let options = PgPoolOptions::new()
        .max_connections(most)
        .acquire_timeout(WAITS)
        .idle_timeout(Duration::from_secs(60));
    options.connect_lazy_with((*stores.connect_options()).clone())
}

/// Whether Postgres gave up waiting for a lock (`lock_not_available`).
fn ran_out(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db) if db.code().as_deref() == Some("55P03"))
}

#[cfg(test)]
#[path = "tests_locks.rs"]
mod tests;
