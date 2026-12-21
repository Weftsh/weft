//! Changes as held claims wait for them (decision 0043, `specs/tla/HeldClaim.tla`): a counter per team that
//! moves whenever something of the team changes, here or, through the store's change feed, on another control
//! plane. A claim subscribes to its team's counter before it reads anything, so a change made after its read
//! always moves a counter it is watching.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use tokio::sync::watch;
use weft_domain::TeamId;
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
        let mut teams = self.teams.lock().unwrap_or_else(PoisonError::into_inner);
        // Counters nobody waits on any more go, so the map holds only teams with a claim held.
        teams.retain(|_, counter| counter.receiver_count() > 0);
        teams.entry(team.clone()).or_insert_with(|| watch::channel(0).0).subscribe()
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

/// What a held claim waits on, and how a change is made known.
#[derive(Clone, Default)]
pub struct Changes {
    counters: Arc<Counters>,
    /// The other control planes on the store; `None` when this one is alone (data in memory).
    feed: Option<Arc<dyn Announce>>,
    /// What hears them, until the control plane's loops take it (`hearing`).
    listening: Arc<Mutex<Option<Listening>>>,
    /// Set as the control plane stops: held claims are answered, so they do not hold up the shutdown.
    closing: Arc<AtomicBool>,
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
        Ok(Self { counters, feed: Some(feed), listening, closing: Arc::default() })
    }

    /// What hears the other control planes' changes for as long as it runs, handed over once, to `Loops::of`: with it
    /// ended, by a panic say, claims held here would hear of nothing made elsewhere until their hold ran out.
    pub(crate) fn hearing(&self) -> Option<Listening> {
        self.listening.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// A team's counter, to wait on. Subscribe before reading what the wait is about.
    pub fn subscribe(&self, team: &TeamId) -> watch::Receiver<u64> {
        self.counters.subscribe(team)
    }

    /// The counter of every team's changes, to wait on. Subscribe before reading what the wait is about.
    pub fn subscribe_all(&self) -> watch::Receiver<u64> {
        self.counters.everything.subscribe()
    }

    /// The control plane is stopping: every held claim is answered now, and none is held again.
    pub fn close(&self) {
        self.closing.store(true, Ordering::SeqCst);
        self.counters.heard(&Heard::Everyone);
    }

    pub fn closing(&self) -> bool {
        self.closing.load(Ordering::SeqCst)
    }

    /// How many claims of `team`'s servers are held here now.
    pub fn held(&self, team: &TeamId) -> usize {
        let teams = self.counters.teams.lock().unwrap_or_else(PoisonError::into_inner);
        teams.get(team).map_or(0, watch::Sender::receiver_count)
    }

    /// Something of `team` changed (`None`: of anyone), and the store already has it: claims held here hear at
    /// once, claims held elsewhere through the feed. A feed that fails costs those claims their wait for the
    /// hold to run out, never a change: it is logged, and the request that made the change still succeeds.
    pub async fn announce(&self, team: Option<&TeamId>) {
        self.counters.heard(&team.map_or(Heard::Everyone, |team| Heard::Team(team.clone())));
        if let Some(feed) = &self.feed
            && let Err(error) = feed.announce(team).await
        {
            eprintln!("could not tell the other control planes of a change: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::MemoryChangeFeed;

    use super::*;

    fn team(id: &str) -> TeamId {
        TeamId::parse(id).unwrap()
    }

    #[tokio::test]
    async fn a_change_moves_the_teams_counter_and_no_other() {
        let changes = Changes::default();
        let (shop, blog) = (changes.subscribe(&team("team_shop")), changes.subscribe(&team("team_blog")));
        changes.announce(Some(&team("team_shop"))).await;
        assert!(shop.has_changed().unwrap());
        assert!(!blog.has_changed().unwrap());
        changes.announce(None).await;
        assert!(blog.has_changed().unwrap());
    }

    #[tokio::test]
    async fn a_change_on_another_control_plane_reaches_a_claim_held_here() {
        let store = MemoryChangeFeed::default();
        let (here, there) =
            (Changes::shared(store.clone()).await.unwrap(), Changes::shared(store).await.unwrap());
        let waiting = here.subscribe(&team("team_shop"));
        there.announce(Some(&team("team_shop"))).await;
        assert!(waiting.has_changed().unwrap());
    }

    #[tokio::test]
    async fn a_change_of_any_team_here_or_on_another_control_plane_moves_the_counter_of_everything() {
        let store = MemoryChangeFeed::default();
        let (here, there) =
            (Changes::shared(store.clone()).await.unwrap(), Changes::shared(store).await.unwrap());
        let mut everything = here.subscribe_all();
        here.announce(Some(&team("team_shop"))).await;
        assert!(everything.has_changed().unwrap(), "a team nobody waits on still moves it");
        everything.mark_unchanged();
        there.announce(Some(&team("team_blog"))).await;
        assert!(everything.has_changed().unwrap(), "heard from the other control plane");
    }

    #[tokio::test]
    async fn stopping_wakes_every_held_claim() {
        let changes = Changes::default();
        let waiting = changes.subscribe(&team("team_shop"));
        changes.close();
        assert!(waiting.has_changed().unwrap() && changes.closing());
    }

    #[tokio::test]
    async fn forgets_a_team_once_no_claim_waits_on_it() {
        let changes = Changes::default();
        drop(changes.subscribe(&team("team_shop")));
        let _blog = changes.subscribe(&team("team_blog"));
        let teams = changes.counters.teams.lock().unwrap();
        assert_eq!(teams.keys().cloned().collect::<Vec<_>>(), [team("team_blog")]);
    }
}
