//! Work done side by side, up to a most: how this process does something for each of many (servers asked, domains
//! checked, teams looked after). One after another, a place that never answers holds up everyone after it for as long
//! as its time limit; all at once, one team's thousand domains take every socket there is. ast-grep's
//! `fan-out-without-a-most` keeps this the only way through (decision 0111).

use std::future::Future;
use std::sync::Arc;

use tokio::sync::Semaphore;
use tokio::task::JoinSet;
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
const TEAMS_TOGETHER: usize = 32;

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
    let said =
        came_to.into_iter().map(|came_to| came_to.unwrap_or_else(|| Err("its look panicked".to_owned())));
    teams.into_iter().zip(said).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use tokio::sync::Barrier;

    use super::*;

    #[tokio::test]
    async fn does_everything_in_order_with_no_more_together_than_its_most() {
        let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let work = (0..50_usize).map(|n| {
            let (now, most) = (Arc::clone(&now), Arc::clone(&most));
            async move {
                most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                for _ in n..100 {
                    tokio::task::yield_now().await;
                }
                now.fetch_sub(1, Ordering::SeqCst);
                n
            }
        });
        let done = side_by_side(&[Arc::new(Semaphore::new(8))], work).await;
        assert_eq!(done, (0..50).map(Some).collect::<Vec<_>>());
        assert_eq!(most.load(Ordering::SeqCst), 8);
    }

    /// Each look waits until all of them are under way, so one team at a time would never end.
    #[tokio::test]
    async fn a_team_whose_look_is_slow_or_fails_holds_up_no_other_teams() {
        let teams: Vec<TeamId> = (0..20).map(|n| TeamId::parse(&format!("team_{n}")).unwrap()).collect();
        let all_waiting = Arc::new(Barrier::new(teams.len()));
        let looks = each_team(teams.clone(), |team| {
            let all_waiting = Arc::clone(&all_waiting);
            async move {
                all_waiting.wait().await;
                assert_ne!(team.as_str(), "team_1");
                if team.as_str() == "team_2" { Err("refused".to_owned()) } else { Ok(team) }
            }
        });
        let looked = tokio::time::timeout(Duration::from_secs(10), looks).await.expect("one at a time");
        assert_eq!(looked.iter().filter(|(team, said)| said.as_ref() == Ok(team)).count(), 18);
        assert_eq!(looked[1].1, Err("its look panicked".to_owned()));
        assert_eq!(looked[2].1, Err("refused".to_owned()));
        assert_eq!(looked.into_iter().map(|(team, _)| team).collect::<Vec<_>>(), teams);
    }

    #[tokio::test]
    async fn one_that_panics_gives_its_turn_back() {
        let work = (0..3).map(|n| async move {
            assert!(n != 0, "the first of them");
            n
        });
        assert_eq!(side_by_side(&[Arc::new(Semaphore::new(1))], work).await, [None, Some(1), Some(2)]);
    }
}
