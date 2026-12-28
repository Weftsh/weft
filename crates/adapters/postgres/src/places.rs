//! A share of the connections for work that nobody waits at a screen for (decision 1412, `specs/tla/ClaimPlaces.tla`): as
//! many places as it may have connections, and whoever wants one past that waits in memory, holding none. A place goes
//! with its connection: from before it is asked for until it is back in the pool.

use std::cell::Cell;
use std::future::Future;
use std::sync::Arc;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::connections::InHand;
use crate::door::{Door, News};

tokio::task_local! {
    /// What all of `in_places` is asked in, or none in `without_a_place`.
    static SHARE: Option<Share>;
}

/// Places in a share of the connections, each for one of them. Clones share them.
#[derive(Debug, Clone)]
pub struct Places {
    /// Served in the order asked.
    free: Arc<Semaphore>,
    /// Where all that has had no place yet waits for the one turn there is at waiting for one.
    door: Door,
    /// Other work's places, taken where one of those comes free first.
    beside: Option<Arc<Semaphore>>,
    /// Whether who has a team's lock is in line for them all the same.
    with_locks: bool,
}

impl Places {
    /// As many as `free` has.
    #[must_use]
    pub fn of(free: Arc<Semaphore>) -> Self {
        Self { free, door: Door::default(), beside: None, with_locks: false }
    }

    /// The same, for work that has a place for what it asks under a team's lock too: a loop's, of which many teams' at once
    /// would else take a connection each past the share. Whoever waits for that lock then waits for the place as well.
    #[must_use]
    pub fn under_locks_too(self) -> Self {
        Self { with_locks: true, ..self }
    }

    /// The same places for work of another kind, one of which is in line for its first beside one of this kind: however
    /// many of either there are, a new one of the other waits behind one of them. It takes a place `beside` these where
    /// one is free sooner, and whoever those are for then waits behind it and one more that is new (decision 1416).
    #[must_use]
    pub fn for_another_kind(&self, beside: Arc<Semaphore>) -> Self {
        Self { beside: Some(beside), ..Self::of(Arc::clone(&self.free)) }
    }

    /// The next that is free, of those beside these first, or none once these are closed.
    async fn next(self) -> Option<OwnedSemaphorePermit> {
        let Some(beside) = self.beside else { return self.free.acquire_owned().await.ok() };
        tokio::select! {
            biased;
            place = beside.acquire_owned() => place.ok(),
            place = self.free.acquire_owned() => place.ok(),
        }
    }

    /// Lets all who wait for one go on without, and whoever would.
    pub fn close(&self) {
        self.door.close();
        self.free.close();
    }
}

/// What one of `in_places` has.
struct Share {
    places: Places,
    /// Whether it has had a place.
    begun: Cell<bool>,
    /// What says that it has news while it waits for its first (`go_first_once`).
    news: Cell<Option<News>>,
    /// Its connection between two statements, with the place of that.
    hand: Cell<Option<InHand>>,
    /// The place of its last transaction. Who has a transaction ends it without a word to these stores, so its place goes
    /// to what is asked next, or as nothing is.
    left: Cell<Option<OwnedSemaphorePermit>>,
    /// Once more for each team's lock it has.
    locks: Arc<()>,
}

/// Kept with a team's lock that something in a share has: until it is dropped, that one asks without a place.
pub(crate) struct PastTheShare(#[expect(dead_code, reason = "counted, never read")] Arc<()>);

impl Share {
    /// Whether what it asks now is asked without a place: under a team's lock, whose others would wait in line with it
    /// (but for `Places::under_locks_too`), or with the places closed.
    fn is_past(&self) -> bool {
        let has_a_lock = Arc::strong_count(&self.locks) > 1;
        (has_a_lock && !self.places.with_locks) || self.places.free.is_closed()
    }

    fn has_one_without_a_place(&self) -> bool {
        let hand = self.hand.take();
        let without = hand.as_ref().is_some_and(|lent| !lent.has_a_place());
        self.hand.set(hand);
        without
    }
}

/// Runs `work`, which asks the database one thing after another, in `places`: what it asks in a row is asked on one
/// connection, which costs the database one ping at the end and not one a statement. It has a place for that, waited for
/// in line and without a limit. **Whatever `work` waits for that is not the database is waited for in
/// [`without_a_place`]**, or a place is held for nothing and everybody else in line waits for it too.
///
/// All that runs in the same `places` has no more connections at once than those, but for one given back after a
/// transaction, whose last two pings nobody can wait for. Of all that has had no place yet one alone is in line, so what
/// is begun waits behind one that is not, however many there are, or one of each kind (`Places::for_another_kind`). They
/// are in line in the order they came, but for `go_first_once`. Once
/// `places` are closed it asks without one, and so it does while it has a team's lock (`Locks`): whoever waits for that
/// lock would else wait in line for a place too.
pub async fn in_places<T>(places: &Places, work: impl Future<Output = T>) -> T {
    let all = async {
        let came_to = work.await;
        let_go();
        came_to
    };
    let (places, begun, news) = (places.clone(), Cell::new(false), Cell::new(None));
    let share =
        Share { places, begun, news, hand: Cell::new(None), left: Cell::new(None), locks: Arc::default() };
    SHARE.scope(Some(share), all).await
}

/// Runs `wait`, which waits for something that is not the database's to give, or asks in a share of its own: it has none
/// of the places of an `in_places` around it, and that one's connection goes back to the pool.
pub async fn without_a_place<T>(wait: impl Future<Output = T>) -> T {
    let_go();
    SHARE.scope(None, wait).await
}

/// Waits until the `in_places` around this has a place for what it asks next, if it has none: for work that notes the time,
/// or looks how old something is, before it asks. The wait is then over, and none of it comes after that.
pub async fn have_a_place() {
    let has_one = |share: &Share| {
        let hand = share.hand.take();
        let has_one = hand.is_some();
        share.hand.set(hand);
        has_one
    };
    if of_the_share(has_one) == Some(false) {
        leave(next().await);
    }
}

/// Lets the `in_places` around this go past those that wait for their first place as it does, once `changed` says that
/// something did. Of two that go one after another, one at most went past others. For before it asks anything.
pub fn go_first_once(changed: impl Fn() -> bool + Send + Sync + 'static) {
    of_the_share(|share| share.news.set(Some(Box::new(changed))));
}

/// `of` the share this is asked in, if it is in one.
fn of_the_share<T>(of: impl FnOnce(&Share) -> T) -> Option<T> {
    SHARE.try_with(|share| share.as_ref().map(of)).ok().flatten()
}

/// Gives back what an `in_places` around this has in hand, place and all, in a task of its own: nobody waits for its
/// ping. For what is polled and cannot be waited for in [`without_a_place`]; what is asked next waits in line again.
pub fn let_go() {
    drop(of_the_share(|share| share.left.take()));
    if let Some(lent) = of_the_share(|share| share.hand.take()).flatten() {
        // It ends by itself, within its limit.
        // ast-grep-ignore: task-nobody-holds
        tokio::spawn(lent.back());
    }
}

/// The connection of the statement before, where this is asked in a share and nothing was waited for since. One that was
/// had without a place, under a lock given up since, goes back: what is asked now waits in line, holding none.
pub(crate) fn in_hand() -> Option<InHand> {
    if of_the_share(|share| !share.is_past() && share.has_one_without_a_place()) == Some(true) {
        let_go();
    }
    of_the_share(|share| share.hand.take()).flatten()
}

/// Lets what this is asked in, if that is a share, ask without a place for as long as it keeps what this returns.
pub(crate) fn past_the_share() -> Option<PastTheShare> {
    of_the_share(|share| PastTheShare(Arc::clone(&share.locks)))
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

/// A place for the next connection, where this is asked in a share and not past it: the last transaction's, or the next
/// that is free.
pub(crate) async fn next() -> Option<OwnedSemaphorePermit> {
    let of_it = |share: &Share| {
        (!share.is_past())
            .then(|| (share.left.take(), share.begun.replace(true), share.news.take(), share.places.clone()))
    };
    let (left, begun, news, places) = of_the_share(of_it).flatten()?;
    if left.is_some() {
        return left;
    }
    let _next = if begun { None } else { places.door.turn(news).await };
    places.next().await
}

#[cfg(test)]
#[path = "places_tests.rs"]
mod tests;
