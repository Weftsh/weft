//! A share of the connections for work that nobody waits at a screen for (decision 1412, `specs/tla/ClaimPlaces.tla`): as
//! many places as it may have connections, and whoever wants one past that waits in memory, holding none. A place goes
//! with its connection: from before it is asked for until it is back in the pool.

use std::cell::Cell;
use std::future::Future;
use std::sync::Arc;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::connections::InHand;

tokio::task_local! {
    /// What all of `in_places` is asked in, or none in `without_a_place`.
    static SHARE: Option<Share>;
}

/// Places in a share of the connections, each for one of them. Clones share them.
#[derive(Debug, Clone)]
pub struct Places {
    /// Served in the order asked.
    free: Arc<Semaphore>,
    /// The one turn there is at waiting for a place to begin something new.
    begins: Arc<Semaphore>,
}

impl Places {
    /// As many as `free` has.
    #[must_use]
    pub fn of(free: Arc<Semaphore>) -> Self {
        Self { free, begins: Arc::new(Semaphore::new(1)) }
    }

    /// Lets all who wait for one go on without, and whoever would.
    pub fn close(&self) {
        self.begins.close();
        self.free.close();
    }
}

/// What one of `in_places` has.
struct Share {
    places: Places,
    /// Whether it has had a place.
    begun: Cell<bool>,
    /// Its connection between two statements, with the place of that.
    hand: Cell<Option<InHand>>,
    /// The place of its last transaction. Who has a transaction ends it without a word to these stores, so its place goes
    /// to what is asked next, or as nothing is.
    left: Cell<Option<OwnedSemaphorePermit>>,
}

/// Runs `work`, which asks the database one thing after another, in `places`: what it asks in a row is asked on one
/// connection, which costs the database one ping at the end and not one a statement. It has a place for that, waited for
/// in line and without a limit. **Whatever `work` waits for that is not the database is waited for in
/// [`without_a_place`]**, or a place is held for nothing and everybody else in line waits for it too.
///
/// All that runs in the same `places` has no more connections at once than those, but for one given back after a
/// transaction, whose last two pings nobody can wait for. Of all that has had no place yet one alone is in line, so what
/// is begun waits behind one that is not, however many there are. Once `places` are closed it asks without one.
pub async fn in_places<T>(places: &Places, work: impl Future<Output = T>) -> T {
    let all = async {
        let came_to = work.await;
        let_go();
        came_to
    };
    let (places, begun) = (places.clone(), Cell::new(false));
    SHARE.scope(Some(Share { places, begun, hand: Cell::new(None), left: Cell::new(None) }), all).await
}

/// Runs `wait`, which waits for something that is not the database's to give, or asks in a share of its own: it has none
/// of the places of an `in_places` around it, and that one's connection goes back to the pool.
pub async fn without_a_place<T>(wait: impl Future<Output = T>) -> T {
    let_go();
    SHARE.scope(None, wait).await
}

/// `of` the share this is asked in, if it is in one.
fn of_the_share<T>(of: impl FnOnce(&Share) -> T) -> Option<T> {
    SHARE.try_with(|share| share.as_ref().map(of)).ok().flatten()
}

/// Gives back what is in hand, place and all, in a task of its own: nobody waits for its ping.
fn let_go() {
    drop(of_the_share(|share| share.left.take()));
    if let Some(lent) = in_hand() {
        // It ends by itself, within its limit.
        // ast-grep-ignore: task-nobody-holds
        tokio::spawn(lent.back());
    }
}

/// The connection of the statement before, where this is asked in a share and nothing was waited for since.
pub(crate) fn in_hand() -> Option<InHand> {
    of_the_share(|share| share.hand.take()).flatten()
}

/// Keeps `lent` for the next statement of the share, and returns what is to be given back instead: itself where this is
/// in none, or where it failed.
pub(crate) fn keep(lent: InHand) -> Option<InHand> {
    if !lent.sound {
        return Some(lent);
    }
    let mut lent = Some(lent);
    // One there already would be of two statements asked at once.
    of_the_share(|share| lent = share.hand.replace(lent.take()));
    lent
}

/// Leaves the place of a transaction to what is asked after it.
pub(crate) fn leave(place: Option<OwnedSemaphorePermit>) {
    of_the_share(|share| share.left.set(place));
}

/// A place for the next connection, where this is asked in a share: the last transaction's, or the next that is free.
pub(crate) async fn next() -> Option<OwnedSemaphorePermit> {
    let (left, begun, places) =
        of_the_share(|share| (share.left.take(), share.begun.replace(true), share.places.clone()))?;
    if left.is_some() {
        return left;
    }
    let _next = if begun { None } else { places.begins.acquire_owned().await.ok() };
    places.free.acquire_owned().await.ok()
}

#[cfg(test)]
#[path = "places_tests.rs"]
mod tests;
