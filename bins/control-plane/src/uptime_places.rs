//! What an uptime pass takes of the database, and what of it still fits into its minute (decision 0055). Up to 500 checks
//! are under way at once, and each asks the database before and after it asks its production: all together they had every
//! connection there is for seconds, and whoever opened a page then waited. So a pass has two places, each one connection,
//! and it makes a check only while what the check found can be kept before the next minute's pass is due. Not every check
//! has room in a minute then, so the teams share it: the one that took the least goes next.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::{Semaphore, SemaphorePermit, oneshot, watch};
use tokio::time::Instant;
use weft_adapter_postgres::{Shares, on_one_connection};
use weft_domain::TeamId;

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
    fn claim(&self) -> Duration {
        self.claiming.checked_div(self.claims).unwrap_or_default()
    }

    /// What a keep is reckoned to take: the longest of this pass, and no less than one that tells a team, by what a claim
    /// took in this pass.
    fn keep(&self) -> Duration {
        self.longest_keep.max(self.claim().saturating_mul(TELLING))
    }

    /// For one more check `into` a pass that has `places`: it starts if the longest it may take, and then keeping it and
    /// all that are under way, are over in time.
    fn next(&self, into: Duration, places: usize) -> Next {
        let (claim, keep) = (self.claim(), self.keep());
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

/// What a team took of the places in this pass, and how many of its checks are claimed and not yet kept.
#[derive(Debug, Default)]
struct Took {
    places: Duration,
    under_way: u32,
}

/// Who claims next. One claim at a time asks for a place, and places are given in the order asked, so what was found
/// waits for one claim at most, and not for the hundreds that are due.
#[derive(Debug, Default)]
struct Line {
    claiming: bool,
    /// In the order they came.
    waiting: Vec<(TeamId, oneshot::Sender<()>)>,
    teams: HashMap<TeamId, Took>,
}

impl Line {
    /// Lets the next one claim: of the team that took the least, each of its checks under way reckoned at a whole `keep`.
    /// So a team whose productions are all down takes what the others leave of a minute, and never their part of it.
    fn move_on(&mut self, keep: Duration) {
        let took = |team: &TeamId| {
            self.teams
                .get(team)
                .map_or(Duration::ZERO, |took| took.places + keep.saturating_mul(took.under_way))
        };
        // Of two that took as much, the first that came.
        let least = self.waiting.iter().enumerate().min_by_key(|(_, (team, _))| took(team));
        let next = least.map(|(at, _)| at).map(|at| self.waiting.remove(at));
        self.claiming = next.is_some_and(|(_, turn)| turn.send(()).is_ok());
    }
}

/// `due` with the first of each team before any team's second, and otherwise as it was: the most that are checked together
/// may be fewer than are due, and one team's would else be all that ask to be claimed.
pub(crate) fn each_team_in_turn<T>(due: Vec<T>, team: impl Fn(&T) -> &TeamId) -> Vec<T> {
    let mut seen = HashMap::<TeamId, usize>::new();
    let mut turns: Vec<(usize, T)> = due
        .into_iter()
        .map(|one| {
            let nth = seen.entry(team(&one).clone()).or_default();
            *nth += 1;
            (*nth, one)
        })
        .collect();
    turns.sort_by_key(|(nth, _)| *nth);
    turns.into_iter().map(|(_, one)| one).collect()
}

/// One minute's pass, from its first read on.
#[derive(Debug)]
pub(crate) struct Pass {
    places: UptimePlaces,
    began: Instant,
    line: Mutex<Line>,
    pace: watch::Sender<Pace>,
}

/// The turn to claim, until it is over: then the next one's comes.
#[derive(Debug)]
struct Turn<'a>(&'a Pass);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let keep = self.0.pace.borrow().keep();
        self.0.line().move_on(keep);
    }
}

/// A check that is claimed, until it is kept or given up.
#[derive(Debug)]
pub(crate) struct UnderWay<'a> {
    pass: &'a Pass,
    team: TeamId,
}

impl<'a> UnderWay<'a> {
    fn begin(pass: &'a Pass, team: &TeamId) -> Self {
        pass.line().teams.entry(team.clone()).or_default().under_way += 1;
        pass.pace.send_modify(|pace| pace.under_way += 1);
        Self { pass, team: team.clone() }
    }

    /// It had a place for `took`.
    fn took(&self, took: Duration) {
        self.pass.line().teams.entry(self.team.clone()).or_default().places += took;
    }
}

impl Drop for UnderWay<'_> {
    fn drop(&mut self) {
        if let Some(took) = self.pass.line().teams.get_mut(&self.team) {
            took.under_way = took.under_way.saturating_sub(1);
        }
        self.pass.pace.send_modify(|pace| pace.under_way = pace.under_way.saturating_sub(1));
    }
}

impl Pass {
    pub(crate) fn begin(places: &UptimePlaces, began: Instant) -> Self {
        Self { places: places.clone(), began, line: Mutex::default(), pace: watch::Sender::default() }
    }

    fn line(&self) -> MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The turn of one of `team`'s to claim, once it comes. The checks of a pass are only ever stopped all together, so
    /// none that is given its turn is gone.
    async fn turn(&self, team: &TeamId) -> Turn<'_> {
        let comes = {
            let mut line = self.line();
            if line.claiming {
                let (turn, comes) = oneshot::channel();
                line.waiting.push((team.clone(), turn));
                Some(comes)
            } else {
                line.claiming = true;
                None
            }
        };
        if let Some(comes) = comes {
            // The line is this pass's own and drops no one unasked, so it always comes.
            let _ = comes.await;
        }
        Turn(self)
    }

    /// What `read` comes to, asked in one of the places.
    pub(crate) async fn read<T>(&self, read: impl Future<Output = T>) -> T {
        let _place = self.places.place().await;
        on_one_connection(read).await
    }

    /// What `claim` comes to for one of `team`'s, asked in one of the places once its turn comes, or `None` with nothing
    /// asked where what it claims would not be kept in time.
    pub(crate) async fn claim<T>(
        &self,
        team: &TeamId,
        claim: impl Future<Output = T>,
    ) -> Option<(UnderWay<'_>, T)> {
        let _turn = self.turn(team).await;
        let mut paces = self.pace.subscribe();
        loop {
            let place = self.places.place().await;
            // Looked at after the wait, which may have been long.
            let pace = *paces.borrow_and_update();
            match pace.next(self.began.elapsed(), self.places.most) {
                Next::Starts => {
                    let (under_way, asked) = (UnderWay::begin(self, team), Instant::now());
                    let came_to = on_one_connection(claim).await;
                    let took = asked.elapsed();
                    under_way.took(took);
                    self.pace.send_modify(|pace| {
                        pace.claims += 1;
                        pace.claiming += took;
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

    /// What `keep` comes to, asked in one of the places: it ends the check that was `under_way`. `None` with nothing asked
    /// where it would run into the next minute, which happens only when keeping turned out slower than was reckoned: that
    /// one check is lost, as one is whose control plane stops, where the next minute's of every team would have been.
    pub(crate) async fn keep<T>(&self, under_way: UnderWay<'_>, keep: impl Future<Output = T>) -> Option<T> {
        let _place = self.places.place().await;
        if self.began.elapsed() + self.pace.borrow().keep() > OVER {
            return None;
        }
        let asked = Instant::now();
        let came_to = on_one_connection(keep).await;
        let took = asked.elapsed();
        under_way.took(took);
        self.pace.send_modify(|pace| pace.longest_keep = pace.longest_keep.max(took));
        Some(came_to)
    }
}

#[cfg(test)]
#[path = "uptime_places_tests.rs"]
mod tests;
