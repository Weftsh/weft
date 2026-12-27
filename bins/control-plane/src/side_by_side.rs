//! Work done side by side, up to a most: how this process does something for each of many (servers asked, domains
//! checked, teams looked after). One after another, a place that never answers holds up everyone after it for as long
//! as its time limit; all at once, one team's thousand domains take every socket there is. ast-grep's
//! `fan-out-without-a-most` keeps this the only way through (decision 0111).

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;
use tokio::task::{Id, JoinSet};
use tokio::time::Instant;
use weft_domain::TeamId;

/// Runs each of `work`, each holding one of every one of `turns` for as long as it takes (a team's own first, then
/// everyone's: `TeamTurns`), and answers what each came to in the order given, or `None` for one that panicked. Calls
/// sharing `turns` share their most. Work still under way stops when the caller does.
pub async fn side_by_side<T, F>(turns: &[Arc<Semaphore>], work: impl IntoIterator<Item = F>) -> Vec<Option<T>>
where
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    all_of(started(work.into_iter().map(|one| (turns.to_vec(), one)))).await
}

/// The same, each of `work` with the turns it takes: where one pass does many teams' work, each holds its own team's.
pub async fn each_in_its_turns<T, F>(
    work: impl IntoIterator<Item = (Vec<Arc<Semaphore>>, F)>,
) -> Vec<Option<T>>
where
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    all_of(started(work)).await
}

/// The same for each of `list`, where a piece of `work` is only to begin within `limit`: it is told until when, and asks
/// just before it begins, once it has waited for all it waits for. The clock starts here, with the list complete: what it
/// took to learn who is on it takes nobody's time (decision 1288).
pub async fn begun_within<I, T, F>(
    limit: Duration,
    list: Vec<I>,
    mut work: impl FnMut(I, Begins) -> (Vec<Arc<Semaphore>>, F),
) -> Vec<Option<T>>
where
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    let begins = Begins { from: Instant::now(), limit };
    each_in_its_turns(list.into_iter().map(|one| work(one, begins))).await
}

/// Until when a list's work may begin.
#[derive(Debug, Clone, Copy)]
pub struct Begins {
    from: Instant,
    limit: Duration,
}

impl Begins {
    /// Whether what begins now begins in time.
    pub fn in_time(self) -> bool {
        self.from.elapsed() < self.limit
    }

    /// As work is told that began to wait `ago`.
    #[cfg(test)]
    pub(crate) fn since(ago: Duration, limit: Duration) -> Self {
        Self { from: Instant::now().checked_sub(ago).unwrap(), limit }
    }
}

/// Each of `work` begun, waiting for its turns first, with its place among them.
fn started<T, F>(work: impl IntoIterator<Item = (Vec<Arc<Semaphore>>, F)>) -> JoinSet<(usize, T)>
where
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    let mut under_way = JoinSet::new();
    for (place, (turns, one)) in work.into_iter().enumerate() {
        under_way.spawn(async move {
            // Never closed, so a turn always comes; held until this one is done.
            let mut held = Vec::with_capacity(turns.len());
            for turn in turns {
                held.push(turn.acquire_owned().await.ok());
            }
            (place, one.await)
        });
    }
    under_way
}

/// What each came to, in its place.
async fn all_of<T: 'static>(mut under_way: JoinSet<(usize, T)>) -> Vec<Option<T>> {
    let mut found: Vec<Option<T>> = Vec::new();
    found.resize_with(under_way.len(), || None);
    while let Some(done) = under_way.join_next().await {
        if let Ok((place, came_to)) = done
            && let Some(slot) = found.get_mut(place)
        {
            *slot = Some(came_to);
        }
    }
    found
}

/// The most teams one pass looks after at once, where nothing it needs is scarcer.
pub const TEAMS_TOGETHER: usize = 32;

/// `look` taken at each of `teams` side by side, and what each came to, in the order given: a team whose cloud or bucket
/// is slow holds up nobody else's look.
pub async fn each_team<T, F>(
    teams: Vec<TeamId>,
    look: impl Fn(TeamId) -> F,
) -> Vec<(TeamId, Result<T, String>)>
where
    T: Send + 'static,
    F: Future<Output = Result<T, String>> + Send + 'static,
{
    teams_together(TEAMS_TOGETHER, teams, look).await
}

/// `each_team`, `most` of them at once.
pub async fn teams_together<T, F>(
    most: usize,
    teams: Vec<TeamId>,
    look: impl FnMut(TeamId) -> F,
) -> Vec<(TeamId, Result<T, String>)>
where
    T: Send + 'static,
    F: Future<Output = Result<T, String>> + Send + 'static,
{
    let looks: Vec<F> = teams.iter().cloned().map(look).collect();
    let came_to = side_by_side(&[Arc::new(Semaphore::new(most))], looks).await;
    let said = came_to.into_iter().map(|came_to| came_to.unwrap_or_else(|| Err(PANICKED.to_owned())));
    teams.into_iter().zip(said).collect()
}

const PANICKED: &str = "its look panicked";

/// Looks at teams that each begin and end at a time of their own, for a loop that waits for none of them: a few at once,
/// and of one team never two. Those still under way stop when this is dropped.
#[derive(Debug)]
pub struct LooksUnderWay<T> {
    turns: Arc<Semaphore>,
    looks: JoinSet<Result<T, String>>,
    teams: HashMap<Id, TeamId>,
}

impl<T: Send + 'static> LooksUnderWay<T> {
    /// None yet, and no more than `most` of them at once.
    pub fn at_most(most: usize) -> Self {
        Self { turns: Arc::new(Semaphore::new(most)), looks: JoinSet::new(), teams: HashMap::new() }
    }

    /// Whether a look at `team` was begun and `next` has not said yet what it came to.
    pub fn has(&self, team: &TeamId) -> bool {
        self.teams.values().any(|under_way| under_way == team)
    }

    /// Begins `look` at `team` once it has a turn, unless one at that team is under way.
    pub fn begin(&mut self, team: TeamId, look: impl Future<Output = Result<T, String>> + Send + 'static) {
        if self.has(&team) {
            return;
        }
        let turns = Arc::clone(&self.turns);
        let begun = self.looks.spawn(async move {
            let _turn = turns.acquire_owned().await.map_err(|closed| closed.to_string())?;
            look.await
        });
        self.teams.insert(begun.id(), team);
    }

    /// The next look to end, and what it came to; `None` while none is under way. A caller that stops waiting loses none.
    pub async fn next(&mut self) -> Option<(TeamId, Result<T, String>)> {
        let (look, came_to) = match self.looks.join_next_with_id().await? {
            Ok(ended) => ended,
            Err(error) => (error.id(), Err(PANICKED.to_owned())),
        };
        self.teams.remove(&look).map(|team| (team, came_to))
    }
}

#[cfg(test)]
#[path = "side_by_side_tests.rs"]
mod tests;
