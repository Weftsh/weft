//! How many of the database's connections the control plane's loops may have at once (decision 1288). A loop that works
//! for many teams side by side has a limit on how much of that goes on at once, but each piece of it asks the database:
//! all together they had every connection there is, and whoever opened a page then waited.

use std::future::Future;
use std::sync::Arc;

use tokio::sync::{Semaphore, SemaphorePermit};
use weft_adapter_postgres::{Places as Share, Shares, have_a_place, on_one_connection};
use weft_application::{Comes, Turns};

/// Places at the database, each one connection. Clones share them.
#[derive(Debug, Clone)]
pub(crate) struct Places {
    most: usize,
    /// Served in the order asked.
    free: Arc<Semaphore>,
    /// The one turn there is at waiting for a place to begin something new.
    begins: Arc<Semaphore>,
}

impl Places {
    /// Two of the `connections` this control plane may open, and one where they are fewer than ten.
    pub(crate) fn among(connections: u32) -> Self {
        let most = if connections < 10 { 1 } else { 2 };
        Self { most, free: Arc::new(Semaphore::new(most)), begins: Arc::new(Semaphore::new(1)) }
    }

    pub(crate) fn most(&self) -> usize {
        self.most
    }

    /// One of them, until it is dropped.
    pub(crate) async fn place(&self) -> Option<SemaphorePermit<'_>> {
        // Never closed, so a place always comes.
        self.free.acquire().await.ok()
    }

    /// One to begin something with that is to be ended soon after, and asks for a place again to end it. Only one such
    /// waits among those that ask for a place, the others for that one: so what is begun waits behind one that is not,
    /// however many there are.
    pub(crate) async fn place_to_begin(&self) -> Option<SemaphorePermit<'_>> {
        let _next = self.begins.acquire().await.ok();
        self.place().await
    }

    /// What `work` comes to, which asks the database and waits for nothing else, in a place of its own: that is free
    /// again once the connection is back. A loop that asks a bucket, a server or a cloud on its way calls this before it
    /// and again after, and holds no place in between.
    pub(crate) async fn ask<T>(&self, work: impl Future<Output = T>) -> T {
        let _place = self.place().await;
        on_one_connection(work).await
    }

    /// The same places for work that `in_places` runs: it has one from what it asks first until it waits for something else.
    /// What it asks under a team's lock it asks in one too, or as many teams' looks as there are locks were past them.
    pub(crate) fn in_a_row(&self) -> Share {
        Share::of(self.themselves()).under_locks_too()
    }

    /// The places themselves, for what may take one while no loop does (`claim_places.rs`).
    pub(crate) fn themselves(&self) -> Arc<Semaphore> {
        Arc::clone(&self.free)
    }

    /// How many nobody has.
    #[cfg(test)]
    pub(crate) fn free(&self) -> usize {
        self.free.available_permits()
    }
}

/// A look of the autoscaler has its turn when it has a place, in those it runs in.
#[derive(Debug)]
pub(crate) struct AtTheDatabase;

impl Turns for AtTheDatabase {
    fn comes(&self) -> Comes<'_> {
        Box::pin(have_a_place())
    }
}

impl Default for Places {
    /// What a control plane has that is told nothing of its database.
    fn default() -> Self {
        Self::among(Shares::default().all())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_of_ten_connections_are_a_sets_and_one_of_fewer() {
        assert_eq!([5, 9, 10, 40].map(|connections| Places::among(connections).most()), [1, 1, 2, 2]);
        assert_eq!(Places::default().most(), 2);
    }

    #[tokio::test]
    async fn work_that_fails_panics_or_is_given_up_gives_its_place_back() {
        let places = Places::among(5);
        assert_eq!(
            places.ask(async { Err::<(), _>("the database is away") }).await,
            Err("the database is away")
        );
        assert_eq!(places.free(), 1);
        let (panics, stays) = (places.clone(), places.clone());
        let panicked = tokio::spawn(async move { panics.ask(async { panic!("made up") }).await });
        assert!(panicked.await.unwrap_err().is_panic());
        assert_eq!(places.free(), 1);
        let given_up = tokio::spawn(async move { stays.ask(std::future::pending::<()>()).await });
        tokio::task::yield_now().await;
        assert_eq!(places.free(), 0);
        given_up.abort();
        assert!(given_up.await.unwrap_err().is_cancelled());
        assert_eq!(places.free(), 1);
    }
}
