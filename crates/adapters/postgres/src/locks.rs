//! A team's lock held while another service is asked: its edge while a cloud moves an address (decision 0086), its
//! billing while Stripe is (decision 0087). Its holder asks the stores for a connection meanwhile, so locks may take only
//! their share of the connections (`shares`, decision 0244): were every one of them held by a lock or by who waits for
//! one, the holder would wait for a connection that never comes, and every team would wait on it. And of those waiting
//! for the same lock in this process, one alone waits in Postgres, so a team never takes the locks' share from the
//! others either.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use sqlx::{Postgres, Transaction};
use tokio::sync::{Mutex as Turn, OwnedMutexGuard, OwnedSemaphorePermit, Semaphore};

use crate::connections::Connections;
use crate::places::{PastTheShare, past_the_share, without_a_place};
use crate::shares::Shares;

/// How long one who wants a team's lock waits for it in all: for its turn here, for one of the locks' places, and for the lock
/// itself, which another control plane may hold.
const WAITS: Duration = Duration::from_secs(20);

/// What one who did not get a lock in time is told.
pub(crate) const STILL_CHANGING: &str = "another change is still being made";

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
    _place: OwnedSemaphorePermit,
    _turn: OwnedMutexGuard<()>,
    /// Where a claim has it: what that asks meanwhile waits for no place of the claims' (decision 1412). Last, so that the
    /// claim is in line again only once it has given the lock up.
    _past: Option<PastTheShare>,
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

/// The locks this control plane holds, on connections of the stores' own pool.
#[derive(Debug, Clone)]
pub(crate) struct Locks {
    pool: Connections,
    /// One for each connection that locks may take at once.
    places: Arc<Semaphore>,
    turns: Arc<Mutex<HashMap<String, Weak<Turn<()>>>>>,
}

impl Locks {
    /// The locks held while another service is asked, and the same locks for a deploy to go live under, whose places
    /// are apart so that no number of checkouts that wait for Stripe keeps a finished deploy from going live.
    pub(crate) fn sharing(pool: &Connections, shares: Shares) -> (Self, Self) {
        let locks = Self { pool: pool.clone(), places: places(shares.locks()), turns: Arc::default() };
        let for_deploys = Self { places: places(shares.deploy_locks()), ..locks.clone() };
        (locks, for_deploys)
    }

    /// Takes the lock named `name`, which every control plane on this database knows by it, waiting while another
    /// holds it; or says why it could not.
    pub(crate) async fn take(&self, name: &str) -> Result<PgLock, String> {
        self.take_among(name, usize::MAX, WAITS).await.map_err(|not_had| match not_had {
            NotHad::Busy => format!("{STILL_CHANGING} ({name}): try again in a moment"),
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
        // A lock's connection is of the locks' own share, and a claim that waits for one keeps no place of the claims'.
        let had = without_a_place(self.had(name, most_waiting, within)).await?;
        Ok(PgLock { _past: past_the_share(), ..had })
    }

    async fn had(&self, name: &str, most_waiting: usize, within: Duration) -> Result<PgLock, NotHad> {
        let until = tokio::time::Instant::now() + within;
        let failed = |error: sqlx::Error| NotHad::Failed(error.to_string());
        let turn = self.turn(name, most_waiting).ok_or(NotHad::Busy)?;
        let turn = tokio::time::timeout_at(until, turn.lock_owned()).await.map_err(|_| NotHad::Busy)?;
        // Asked for only in its turn, so those who wait for one team's lock keep no place from the other teams.
        let place = tokio::time::timeout_at(until, Arc::clone(&self.places).acquire_owned()).await;
        let place = place.map_err(|_| NotHad::Busy)?.map_err(|closed| NotHad::Failed(closed.to_string()))?;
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
        Ok(PgLock { tx, _place: place, _turn: turn, _past: None })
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

fn places(most: u32) -> Arc<Semaphore> {
    Arc::new(Semaphore::new(usize::try_from(most).unwrap_or(Semaphore::MAX_PERMITS)))
}

/// Whether Postgres gave up waiting for a lock (`lock_not_available`).
fn ran_out(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db) if db.code().as_deref() == Some("55P03"))
}

#[cfg(test)]
#[path = "tests_locks.rs"]
mod tests;
