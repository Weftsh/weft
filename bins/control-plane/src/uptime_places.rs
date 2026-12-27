//! What an uptime pass takes of the database, and what of it still fits into its minute (decision 0055). Up to 500 checks
//! are under way at once, and each asks the database before and after it asks its production: all together they had every
//! connection there is for seconds, and whoever opened a page then waited. So a pass has two places, each one connection,
//! and it makes a check only while what the check found can be kept before the next minute's pass is due.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Mutex, Semaphore, SemaphorePermit, watch};
use tokio::time::Instant;
use weft_adapter_postgres::{Shares, on_one_connection};

/// How long after its start a pass is over. It starts a second into the minute, and one that ran into the next would have
/// that one's checks left out: a second is left for what nobody can reckon.
const OVER: Duration = Duration::from_secs(58);

/// How long a check of a production that does not answer takes (decision 0055).
const LOOK: Duration = Duration::from_secs(10);

/// A check that takes production down asks the database this many times what a claim does, and nobody knows before it is
/// made which one will: `database_trips_uptime_places_tests.rs` counts both.
pub(crate) const TELLING: u32 = 12;

/// How many connections a pass may have at once.
#[derive(Debug, Clone)]
pub(crate) struct UptimePlaces {
    most: usize,
    /// Served in the order asked.
    free: Arc<Semaphore>,
}

impl UptimePlaces {
    /// Two of the `connections` this control plane may open, and one where they are fewer than ten.
    pub(crate) fn among(connections: u32) -> Self {
        let most = if connections < 10 { 1 } else { 2 };
        Self { most, free: Arc::new(Semaphore::new(most)) }
    }

    async fn place(&self) -> Option<SemaphorePermit<'_>> {
        // Never closed, so a place always comes.
        self.free.acquire().await.ok()
    }
}

impl Default for UptimePlaces {
    /// What a control plane has that is told nothing of its database.
    fn default() -> Self {
        Self::among(Shares::default().all())
    }
}

/// How fast the database is in this pass, and what is still to be kept.
#[derive(Debug, Clone, Copy, Default)]
struct Pace {
    /// The checks claimed and not yet kept.
    under_way: usize,
    claims: u32,
    claiming: Duration,
    longest_keep: Duration,
}

/// Whether one more check may be claimed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Starts,
    /// Not before one of those under way is kept.
    Waits,
    /// Not in this minute.
    Late,
}

impl Pace {
    /// For one more check `into` a pass that has `places`: it starts if the longest it may take, and then keeping it and
    /// all that are under way, are over in time. Each keep is reckoned as the longest of this pass, and as no less than one
    /// that tells a team, by what a claim took in this pass.
    fn next(&self, into: Duration, places: usize) -> Next {
        let claim = self.claiming.checked_div(self.claims).unwrap_or_default();
        let keep = self.longest_keep.max(claim.saturating_mul(TELLING));
        let fits = |checks: usize| {
            let turns = u32::try_from(checks.div_ceil(places)).unwrap_or(u32::MAX);
            into + claim + LOOK + keep.saturating_mul(turns) <= OVER
        };
        match (fits(self.under_way + 1), self.under_way > 0 && fits(1)) {
            (true, _) => Next::Starts,
            (false, true) => Next::Waits,
            (false, false) => Next::Late,
        }
    }
}

/// One minute's pass, from its first read on.
#[derive(Debug)]
pub(crate) struct Pass {
    places: UptimePlaces,
    began: Instant,
    /// The one claim that asks for a place. Places are given in the order asked, so what was found waits for one claim
    /// at most, and not for the hundreds that are due.
    claims: Mutex<()>,
    pace: watch::Sender<Pace>,
}

/// A check that is claimed, until it is kept or given up.
#[derive(Debug)]
pub(crate) struct UnderWay<'a>(&'a Pass);

impl Drop for UnderWay<'_> {
    fn drop(&mut self) {
        self.0.pace.send_modify(|pace| pace.under_way = pace.under_way.saturating_sub(1));
    }
}

impl Pass {
    pub(crate) fn begin(places: &UptimePlaces, began: Instant) -> Self {
        Self { places: places.clone(), began, claims: Mutex::default(), pace: watch::Sender::default() }
    }

    /// What `read` comes to, asked in one of the places.
    pub(crate) async fn read<T>(&self, read: impl Future<Output = T>) -> T {
        let _place = self.places.place().await;
        on_one_connection(read).await
    }

    /// What `claim` comes to, asked in one of the places once its turn comes, or `None` with nothing asked where what it
    /// claims would not be kept in time.
    pub(crate) async fn claim<T>(&self, claim: impl Future<Output = T>) -> Option<(UnderWay<'_>, T)> {
        let _turn = self.claims.lock().await;
        let mut paces = self.pace.subscribe();
        loop {
            let place = self.places.place().await;
            // Looked at after the wait, which may have been long.
            let pace = *paces.borrow_and_update();
            match pace.next(self.began.elapsed(), self.places.most) {
                Next::Starts => {
                    self.pace.send_modify(|pace| pace.under_way += 1);
                    let (under_way, asked) = (UnderWay(self), Instant::now());
                    let came_to = on_one_connection(claim).await;
                    self.pace.send_modify(|pace| {
                        pace.claims += 1;
                        pace.claiming += asked.elapsed();
                    });
                    return Some((under_way, came_to));
                }
                Next::Late => return None,
                Next::Waits => drop(place),
            }
            // The sender is this pass's own, so it is there.
            let _ = paces.changed().await;
        }
    }

    /// What `keep` comes to, asked in one of the places: it ends the check that was `under_way`.
    pub(crate) async fn keep<T>(&self, under_way: UnderWay<'_>, keep: impl Future<Output = T>) -> T {
        let _place = self.places.place().await;
        let asked = Instant::now();
        let came_to = on_one_connection(keep).await;
        self.pace.send_modify(|pace| pace.longest_keep = pace.longest_keep.max(asked.elapsed()));
        drop(under_way);
        came_to
    }
}

#[cfg(test)]
#[path = "uptime_places_tests.rs"]
mod tests;
