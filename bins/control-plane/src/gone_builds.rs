//! The builds and caches of deployments that are gone leave their teams' buckets (decision 0258; `SweepReads` to
//! `SweepNotes` of `specs/tla/PreviewRemoval.tla`). Every control plane looks as it starts and every ten minutes; two at
//! once delete the same things once, since deleting what is gone changes nothing, and note one pass. Each team's go apart
//! from every other's, and one whose bucket fails or keeps the pass waiting is left for the next. A team with no bucket is
//! not looked at: what is in one it disconnected stays there, until it connects it again. All a pass asks the database it
//! asks in the places the loops share, and it holds none while a bucket is asked (decision 1288).

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::time::{Instant, timeout};
use weft_application::bucket_clearing::{Clearing, Emptied, TeamsProjects};
use weft_domain::{ProjectId, TeamId, Timestamp};
use weft_ports::{
    BucketPasses, Clock, DeploymentStoreError, ProjectStore, StorageStore, StoreError, StoreOperation,
    Uncleared,
};

use crate::loop_places::Places;
use crate::side_by_side::each_team;
use crate::state::{AppState, Stores};

/// How often they are looked for.
pub const LOOK_EVERY: Duration = Duration::from_secs(600);

/// The longest one pass waits on one team's bucket, for all it asks of it. Waiting for the database is not the bucket's.
const A_TEAMS_TIME: Duration = Duration::from_secs(60);

pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        look(&state).await;
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

/// One pass over every team's bucket.
pub async fn look<S: Stores>(state: &AppState<S>) {
    look_within(state, A_TEAMS_TIME).await;
}

/// One pass, waiting no longer than `each` on any one team's bucket.
async fn look_within<S: Stores>(state: &AppState<S>, each: Duration) {
    let projects = wait_for_a_pass(state).await.unwrap_or_else(|error| {
        tracing::error!(error, "could not look for teams whose buckets hold builds of gone previews");
        BTreeMap::new()
    });
    let looked = each_team(projects.keys().cloned().collect(), |team| {
        let (state, projects) = (state.clone(), projects.get(&team).cloned().unwrap_or_default());
        async move { of_a_bucket(&state, &team, &projects, each).await }
    });
    for (team, came_to) in looked.await {
        if let Err(error) = came_to {
            tracing::warn!(%team, error, "a team's builds of gone previews are left in its bucket for the next pass");
        }
    }
}

/// The teams with a bucket for which something waits, each with its projects.
async fn wait_for_a_pass<S: Stores>(state: &AppState<S>) -> Result<TeamsProjects, String> {
    let places = &state.database.loop_places;
    let connected = places.ask(state.storage.connected()).await.map_err(|e| e.to_string())?;
    let mut projects: TeamsProjects = connected.into_iter().map(|team| (team, Vec::new())).collect();
    for project in places.ask(state.projects.all()).await.map_err(|e| e.to_string())? {
        if let Some(its) = projects.get_mut(&project.team) {
            its.push(project.id);
        }
    }
    let deployments = InPlaces { deployments: &*state.deployments, places };
    clearing(state, &deployments).teams_waiting(projects).await.map_err(|e| e.to_string())
}

fn clearing<'a, S: Stores>(
    state: &'a AppState<S>,
    deployments: &'a InPlaces<'a, S::Deployments>,
) -> Clearing<'a, InPlaces<'a, S::Deployments>, dyn Clock> {
    Clearing { deployments, clock: &*state.clock }
}

/// Clears `team`'s bucket of what waits of its `projects`, waiting no longer than `each` on it in all.
async fn of_a_bucket<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    projects: &[ProjectId],
    each: Duration,
) -> Result<(), String> {
    let places = &state.database.loop_places;
    let deployments = InPlaces { deployments: &*state.deployments, places };
    let clearing = clearing(state, &deployments);
    let gone = clearing.waiting(projects).await.map_err(|e| e.to_string())?;
    if gone.is_empty() {
        // Another control plane's pass was here since.
        return Ok(());
    }
    let bucket = places.ask(state.storage(team).open(&state.buckets)).await.map_err(|e| e.to_string())?;
    match bucket {
        Some(bucket) => {
            let bucket = Within { bucket, each, left: Mutex::new(each) };
            clearing.clear(&bucket, &gone).await.map_err(|e| e.to_string())
        }
        // Disconnected since.
        None => Ok(()),
    }
}

/// The deployments, each thing asked of them in one of the places the loops share.
struct InPlaces<'a, D> {
    deployments: &'a D,
    places: &'a Places,
}

impl<D: BucketPasses> BucketPasses for InPlaces<'_, D> {
    async fn uncleared(
        &self,
        projects: &[ProjectId],
        first_by: Timestamp,
        most: usize,
    ) -> Result<Vec<Uncleared>, DeploymentStoreError> {
        self.places.ask(self.deployments.uncleared(projects, first_by, most)).await
    }

    async fn note_pass(&self, of: &Uncleared, now: Timestamp) -> Result<(), DeploymentStoreError> {
        self.places.ask(self.deployments.note_pass(of, now)).await
    }
}

/// A bucket that is waited on for `each` in all, of which so much is `left`, and asked nothing after.
struct Within<B> {
    bucket: B,
    each: Duration,
    left: Mutex<Duration>,
}

impl<B: Emptied> Emptied for Within<B> {
    async fn let_go(&self, one: &Uncleared, files: &mut usize) -> Result<bool, StoreError> {
        let late = || StoreError::Unavailable {
            operation: StoreOperation::Delete,
            detail: format!("its bucket took longer than {} s", self.each.as_secs()),
        };
        let left = *self.left.lock().unwrap_or_else(PoisonError::into_inner);
        if left.is_zero() {
            return Err(late());
        }
        let asked = Instant::now();
        let let_go = timeout(left, self.bucket.let_go(one, files)).await;
        *self.left.lock().unwrap_or_else(PoisonError::into_inner) = left.saturating_sub(asked.elapsed());
        let_go.unwrap_or_else(|_| Err(late()))
    }
}

#[cfg(test)]
#[path = "gone_builds_tests.rs"]
mod tests;
