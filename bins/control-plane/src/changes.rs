//! Changes as held claims wait for them (decision 0043, `specs/tla/HeldClaim.tla`): a counter per team that
//! moves whenever something of the team changes, here or, through the store's change feed, on another control
//! plane. A claim subscribes to its team's counter before it reads anything, so a change made after its read
//! always moves a counter it is watching. A server's newest claim alone looks again as its team changes (`Hold`):
//! each look reads the team's whole routing table, so a server that held a thousand would have a thousand made of
//! every change its team can make.

use std::collections::HashMap;
use std::future::Future;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::{Instant, timeout_at};
use weft_contracts::MAX_HOLD_SECONDS;
use weft_domain::{ServerId, TeamId, Timestamp};
use weft_ports::{ChangeFeed, ChangeFeedError, Heard, Listening};

/// The change feed as the control plane holds it: whichever adapter, behind one object-safe trait.
pub trait Announce: Send + Sync {
    fn announce<'a>(
        &'a self,
        team: Option<&'a TeamId>,
    ) -> Pin<Box<dyn Future<Output = Result<(), ChangeFeedError>> + Send + 'a>>;

    fn listen(
        &self,
        heard: Arc<dyn Fn(Heard) + Send + Sync>,
    ) -> Pin<Box<dyn Future<Output = Result<Listening, ChangeFeedError>> + Send + '_>>;
}

impl<T: ChangeFeed> Announce for T {
    fn announce<'a>(
        &'a self,
        team: Option<&'a TeamId>,
    ) -> Pin<Box<dyn Future<Output = Result<(), ChangeFeedError>> + Send + 'a>> {
        Box::pin(ChangeFeed::announce(self, team))
    }

    fn listen(
        &self,
        heard: Arc<dyn Fn(Heard) + Send + Sync>,
    ) -> Pin<Box<dyn Future<Output = Result<Listening, ChangeFeedError>> + Send + '_>> {
        Box::pin(ChangeFeed::listen(self, heard))
    }
}

/// Each team's counter, made when a claim first waits on it, and one that moves with every change of anyone's.
struct Counters {
    teams: Mutex<HashMap<TeamId, watch::Sender<u64>>>,
    /// For what looks at every team at once: the names loop (decision 0050).
    everything: watch::Sender<u64>,
}

impl Default for Counters {
    fn default() -> Self {
        Self { teams: Mutex::default(), everything: watch::Sender::new(0) }
    }
}

impl Counters {
    fn subscribe(&self, team: &TeamId) -> watch::Receiver<u64> {
        self.with(team, watch::Sender::subscribe)
    }

    /// `of` the team's counter.
    fn with<T>(&self, team: &TeamId, of: impl FnOnce(&watch::Sender<u64>) -> T) -> T {
        let mut teams = self.teams.lock().unwrap_or_else(PoisonError::into_inner);
        // Counters nobody waits on any more go, so the map holds only teams with a claim held or in line.
        teams.retain(|_, counter| counter.receiver_count() > 0 || counter.sender_count() > 1);
        of(teams.entry(team.clone()).or_insert_with(|| watch::channel(0).0))
    }

    fn heard(&self, heard: &Heard) {
        let bump = |counter: &watch::Sender<u64>| counter.send_modify(|n| *n = n.wrapping_add(1));
        bump(&self.everything);
        let teams = self.teams.lock().unwrap_or_else(PoisonError::into_inner);
        match heard {
            Heard::Team(team) => teams.get(team).into_iter().for_each(bump),
            Heard::Everyone => teams.values().for_each(bump),
        }
    }
}

/// What a server's agent may hold a claim for: one of each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeldFor {
    Work,
    Deliveries,
}

/// The least a claim is held that asked for as long: an agent takes an answer within a second for one of a control plane
/// that holds no claims, and waits before it asks again.
const LEAST_HOLD_MS: u64 = 2_000;

/// How far the clocks of two control planes may be apart: a claim one of them answered at its server's moment may reach
/// the other just before it.
const CLOCKS_APART_MS: u64 = 250;

/// How long a claim of `server`'s is held that asks at `now` for `seconds`: until the server's own moment, which comes
/// round once in as long as it asked for. Held for one time all the same, servers cut off together (a control plane that
/// starts again) would call in together from then on. A claim after a hold that ran to its server's moment comes just
/// after it, so it is held for nearly all it asked. One after a claim that a change or a job answered comes anywhere in
/// the turn, and is held for some part of it, never under `LEAST_HOLD_MS`. The moment is made from the server's id, so
/// every control plane has the same one; one built with another hash costs each server a turn more.
pub fn held_for(server: &ServerId, held: HeldFor, seconds: u64, now: Timestamp) -> Duration {
    let turn = seconds.min(MAX_HOLD_SECONDS) * 1_000;
    if turn <= LEAST_HOLD_MS {
        return Duration::from_millis(turn);
    }
    let mut hasher = DefaultHasher::new();
    (server, held).hash(&mut hasher);
    let left = turn - (now.as_millis() % turn + turn - hasher.finish() % turn) % turn;
    Duration::from_millis(if left <= CLOCKS_APART_MS {
        turn
    } else if left < LEAST_HOLD_MS {
        // Too near to be held until then. Spread over the whole turn, these do not end together either.
        LEAST_HOLD_MS + left * (turn - LEAST_HOLD_MS) / LEAST_HOLD_MS
    } else {
        left
    })
}

/// The place of each server's newest claim: its sender goes as a newer one takes it, which that claim hears.
type Places = Mutex<HashMap<(TeamId, ServerId, HeldFor), watch::Sender<()>>>;

/// A held claim's wait, from when it subscribed to its team's changes until its hold runs out.
#[derive(Debug)]
pub struct Hold {
    team: watch::Receiver<u64>,
    place: watch::Receiver<()>,
    closing: watch::Receiver<bool>,
    until: Instant,
}

impl Hold {
    /// Waits for something to look again for: a change of the team's, or `due`, a time before the hold runs out when
    /// what the claim is for may be there. False once there is nothing more to wait for: the hold ran out, or a newer
    /// claim of this server's looks in its place.
    ///
    /// One whose place was taken is answered only as its hold runs out. Answered at once it would be asked again at
    /// once, and two agents with one server's key (a server copied whole) would take it from each other without end.
    pub async fn again(self, due: Option<Instant>) -> Option<Self> {
        let Self { mut team, mut place, mut closing, until } = self;
        let wake = due.map_or(until, |due| due.min(until));
        tokio::select! {
            biased;
            _ = place.changed() => {
                drop(team);
                let _ = timeout_at(until, closing.wait_for(|closing| *closing)).await;
                None
            }
            woken = timeout_at(wake, team.changed()) => {
                let look = matches!(woken, Ok(Ok(()))) || (woken.is_err() && wake < until);
                look.then_some(Self { team, place, closing, until })
            }
        }
    }
}

/// What a held claim waits on, how a change is made known, and since when claims are heard here.
#[derive(Clone, Default)]
pub struct Changes {
    counters: Arc<Counters>,
    places: Arc<Places>,
    /// The other control planes on the store; `None` when this one is alone (data in memory).
    feed: Option<Arc<dyn Announce>>,
    /// How many changes heard here they are still to be told of.
    untold: Arc<watch::Sender<usize>>,
    /// What hears them, until the control plane's loops take it (`hearing`).
    listening: Arc<Mutex<Option<Listening>>>,
    /// Set as the control plane stops: held claims are answered, so they do not hold up the shutdown.
    closing: Arc<watch::Sender<bool>>,
    /// When the claims this control plane hears began: how long it was there to be called (decision 0069).
    pub(crate) heard_since: Arc<Mutex<weft_domain::Listening>>,
}

impl std::fmt::Debug for Changes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Changes").field("shared", &self.feed.is_some()).finish_non_exhaustive()
    }
}

impl Changes {
    /// Changes shared through `feed` with the other control planes on the store, once it is listening.
    pub async fn shared(feed: impl ChangeFeed + 'static) -> Result<Self, ChangeFeedError> {
        let counters = Arc::new(Counters::default());
        // The listener lives as long as the process: it holds the counters weakly (CLAUDE.md, "Known fixes").
        let weak: Weak<Counters> = Arc::downgrade(&counters);
        let feed: Arc<dyn Announce> = Arc::new(feed);
        let listening = feed
            .listen(Arc::new(move |heard| {
                if let Some(counters) = weak.upgrade() {
                    counters.heard(&heard);
                }
            }))
            .await?;
        let listening = Arc::new(Mutex::new(Some(listening)));
        Ok(Self { counters, places: Arc::default(), feed: Some(feed), listening, ..Self::default() })
    }

    /// What hears the other control planes' changes for as long as it runs, handed over once, to `Loops::of`: with it
    /// ended, by a panic say, claims held here would hear of nothing made elsewhere until their hold ran out.
    pub(crate) fn hearing(&self) -> Option<Listening> {
        self.listening.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// The place of `server`'s newest claim, taken from any it holds already: the only way to wait on a team's
    /// changes. Take it before reading what the wait is about.
    pub fn hold(&self, team: &TeamId, server: &ServerId, held: HeldFor, at_most: Duration) -> Hold {
        let (mine, place) = watch::channel(());
        let mut places = self.places.lock().unwrap_or_else(PoisonError::into_inner);
        // A claim answered has let go of its place: the map holds only servers with one held.
        places.retain(|_, place| place.receiver_count() > 0);
        places.insert((team.clone(), server.clone(), held), mine);
        drop(places);
        let (team, closing) = (self.counters.subscribe(team), self.closing.subscribe());
        Hold { team, place, closing, until: Instant::now() + at_most }
    }

    /// Whether something of `team` changed since now, each time it is asked: what puts a claim that waits for its first
    /// place before others (`claim_places.rs`). It is none of those that look again (`held`).
    pub(crate) fn any_since_now(&self, team: &TeamId) -> impl Fn() -> bool + Send + Sync + 'static {
        let counter = self.counters.with(team, watch::Sender::clone);
        let then = *counter.borrow();
        move || *counter.borrow() != then
    }

    /// The counter of every team's changes, to wait on. Subscribe before reading what the wait is about.
    pub fn subscribe_all(&self) -> watch::Receiver<u64> {
        self.counters.everything.subscribe()
    }

    /// The control plane is stopping: every held claim is answered now, and none is held again.
    pub fn close(&self) {
        self.closing.send_replace(true);
        self.counters.heard(&Heard::Everyone);
    }

    pub fn closing(&self) -> bool {
        *self.closing.borrow()
    }

    /// How many claims of `team`'s servers look again here at its next change.
    pub fn held(&self, team: &TeamId) -> usize {
        let teams = self.counters.teams.lock().unwrap_or_else(PoisonError::into_inner);
        teams.get(team).map_or(0, watch::Sender::receiver_count)
    }

    /// How many claims of `team`'s servers go before others here, once it changes, as they wait for a first place.
    #[cfg(test)]
    pub(crate) fn in_line(&self, team: &TeamId) -> usize {
        let teams = self.counters.teams.lock().unwrap_or_else(PoisonError::into_inner);
        teams.get(team).map_or(0, |counter| counter.sender_count() - 1)
    }

    /// Something of `team` changed (`None`: of anyone), and the store already has it: claims held here hear at
    /// once, claims held elsewhere through the feed. A feed that fails costs those claims their wait for the
    /// hold to run out, never a change: it is logged, and the request that made the change still succeeds.
    pub async fn announce(&self, team: Option<&TeamId>) {
        self.counters.heard(&team.map_or(Heard::Everyone, |team| Heard::Team(team.clone())));
        if let Some(feed) = &self.feed {
            tell(&**feed, team).await;
        }
    }

    /// The same for a request that somebody waits for: claims held here have heard as this returns, and those held
    /// elsewhere hear beside the answer, which would wait for one trip to the database more. A control plane that stops
    /// waits for `all_told`.
    pub fn announce_aside(&self, team: &TeamId) {
        self.counters.heard(&Heard::Team(team.clone()));
        if let Some(feed) = self.feed.clone() {
            let (team, untold) = (team.clone(), Untold::one_more(&self.untold));
            crate::loops::aside(async move {
                tell(&*feed, Some(&team)).await;
                drop(untold);
            });
        }
    }

    /// Waits until the other control planes were told of every change `announce_aside` was given (`Leave` in
    /// `specs/tla/HeldClaim.tla`), or could not be, for which the feed has a limit of its own.
    pub async fn all_told(&self) {
        let _ = self.untold.subscribe().wait_for(|untold| *untold == 0).await;
    }
}

/// Tells the other control planes that something of `team` changed, or says in the log that it could not.
async fn tell(feed: &dyn Announce, team: Option<&TeamId>) {
    if let Err(error) = feed.announce(team).await {
        tracing::warn!(%error, "could not tell the other control planes of a change");
    }
}

/// One change the others are still to be told of, for as long as this is there: a panic ends it too.
struct Untold(Arc<watch::Sender<usize>>);

impl Untold {
    fn one_more(untold: &Arc<watch::Sender<usize>>) -> Self {
        untold.send_modify(|untold| *untold += 1);
        Self(Arc::clone(untold))
    }
}

impl Drop for Untold {
    fn drop(&mut self) {
        self.0.send_modify(|untold| *untold -= 1);
    }
}

#[cfg(test)]
#[path = "changes_tests.rs"]
mod tests;
