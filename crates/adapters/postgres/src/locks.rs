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

/// The most teams this control plane holds a lock of at once: the edges of three teams in each of three clouds, whose
/// providers may be slow (the control plane's `edge.rs`), and one more, so that billing's never waits for those.
const MOST_HELD: u32 = 10;
/// How long one who wants a team's lock waits for it at each of the three places it may wait: its turn here, a
/// connection, and the lock itself, which another control plane may hold.
const WAITS: Duration = Duration::from_secs(20);

/// A team's lock, given back by `give_back`, or once it is dropped.
pub struct PgLock {
    name: String,
    tx: Transaction<'static, Postgres>,
    _turn: OwnedMutexGuard<()>,
}

impl std::fmt::Debug for PgLock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PgLock").finish_non_exhaustive()
    }
}

impl PgLock {
    /// Whether it is the lock named `name`.
    pub(crate) fn is(&self, name: &str) -> bool {
        self.name == name
    }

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
        let options = PgPoolOptions::new()
            .max_connections(MOST_HELD)
            .acquire_timeout(WAITS)
            .idle_timeout(Duration::from_secs(60));
        let pool = options.connect_lazy_with((*stores.connect_options()).clone());
        Self { pool, turns: Arc::default() }
    }

    /// Takes the lock named `name`, which every control plane on this database knows by it, waiting while another
    /// holds it; or says why it could not.
    pub(crate) async fn take(&self, name: &str) -> Result<PgLock, String> {
        let held = || format!("another change is still being made ({name}): try again in a moment");
        let turn = tokio::time::timeout(WAITS, self.turn(name).lock_owned()).await.map_err(|_| held())?;
        let mut tx = self.pool.begin().await.map_err(|error| error.to_string())?;
        sqlx::query("SELECT set_config('lock_timeout', $1, true)")
            .bind(WAITS.as_millis().to_string())
            .execute(&mut *tx)
            .await
            .map_err(|error| error.to_string())?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(name)
            .execute(&mut *tx)
            .await
            .map_err(|error| if ran_out(&error) { held() } else { error.to_string() })?;
        Ok(PgLock { name: name.to_owned(), tx, _turn: turn })
    }

    /// The turn of those here who want `name`; names nobody wants any more are forgotten.
    fn turn(&self, name: &str) -> Arc<Turn<()>> {
        let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
        turns.retain(|_, turn| turn.strong_count() > 0);
        if let Some(turn) = turns.get(name).and_then(Weak::upgrade) {
            return turn;
        }
        let turn = Arc::new(Turn::new(()));
        turns.insert(name.to_owned(), Arc::downgrade(&turn));
        turn
    }
}

/// Whether Postgres gave up waiting for a lock (`lock_not_available`).
fn ran_out(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db) if db.code().as_deref() == Some("55P03"))
}

#[cfg(test)]
#[path = "tests_locks.rs"]
mod tests;
