//! Whose turn it is with a lock held by a transaction, in this control plane. Each such lock keeps a connection of the
//! pool for as long as it is held, and what is done under it takes another: were every one that waits for a lock to wait
//! on a connection of its own, as many as the pool has would leave none for anyone, the lock's holder among them. So they
//! wait here, in memory, one team's after another, so many of a team's at once and no longer than so long.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use weft_domain::TeamId;
use weft_ports::MOST_WAIT_FOR_BILLING;

/// How long one waits for a lock before it is told to ask again: well within an agent's own limit on a call, and within
/// what is left of a job's lease as it is reported.
const WITHIN: Duration = Duration::from_secs(10);

/// The turns with every team's lock.
#[derive(Debug)]
pub(crate) struct Turns {
    /// The locks that may be held at once, whoever's: under half of the pool's connections, so that each has one to
    /// work with.
    all: Arc<Semaphore>,
    /// The teams whose lock is held or waited for.
    teams: Mutex<HashMap<TeamId, Weak<Queue>>>,
    /// How long a lock is waited for, its turn here and the lock itself together.
    pub(crate) within: Duration,
}

/// One team's lock.
#[derive(Debug)]
struct Queue {
    /// Who may be here: the one whose turn it is, and as many as may wait for it.
    places: Arc<Semaphore>,
    turn: Arc<Semaphore>,
}

/// A turn with a team's lock, over when this is dropped.
#[derive(Debug)]
pub(crate) struct Turn {
    _all: OwnedSemaphorePermit,
    _turn: OwnedSemaphorePermit,
    _place: OwnedSemaphorePermit,
    _queue: Arc<Queue>,
}

impl Turns {
    /// The turns for a pool of `connections`, one of which listens for changes and is never given back.
    pub(crate) fn of_a_pool(connections: u32) -> Self {
        let free = usize::try_from(connections.saturating_sub(1)).unwrap_or(usize::MAX);
        let all = (free / 2).clamp(1, Semaphore::MAX_PERMITS);
        Self { all: Arc::new(Semaphore::new(all)), teams: Mutex::default(), within: WITHIN }
    }

    /// A turn with `team`'s lock, waited for; none at once when as many wait for it as may.
    pub(crate) async fn take(&self, team: &TeamId) -> Option<Turn> {
        let queue = self.queue(team);
        let place = Arc::clone(&queue.places).try_acquire_owned().ok()?;
        let turn = Arc::clone(&queue.turn).acquire_owned().await.ok()?;
        // Last, so that a team waiting on itself keeps none of what others could use.
        let all = Arc::clone(&self.all).acquire_owned().await.ok()?;
        Some(Turn { _all: all, _turn: turn, _place: place, _queue: queue })
    }

    fn queue(&self, team: &TeamId) -> Arc<Queue> {
        let mut teams = self.teams.lock().unwrap_or_else(PoisonError::into_inner);
        // One nobody is in goes, so the map holds only teams whose lock is wanted.
        teams.retain(|_, queue| queue.strong_count() > 0);
        if let Some(queue) = teams.get(team).and_then(Weak::upgrade) {
            return queue;
        }
        let queue = Arc::new(Queue {
            places: Arc::new(Semaphore::new(1 + MOST_WAIT_FOR_BILLING)),
            turn: Arc::new(Semaphore::new(1)),
        });
        teams.insert(team.clone(), Arc::downgrade(&queue));
        queue
    }
}
