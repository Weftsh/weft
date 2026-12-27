//! The builds and caches of deployments that are gone leave their teams' buckets (decision 0258; `SweepReads` to
//! `SweepNotes` of `specs/tla/PreviewRemoval.tla`). Every control plane looks as it starts and every ten minutes; two at
//! once delete the same things once, since deleting what is gone changes nothing, and note one pass. Each team's go apart
//! from every other's, and one whose bucket fails or keeps the pass waiting is left for the next. A team with no bucket is
//! not looked at: what is in one it disconnected stays there, until it connects it again.

use std::collections::BTreeMap;
use std::time::Duration;

use weft_application::bucket_clearing::{Clearing, TeamsProjects};
use weft_domain::{ProjectId, TeamId};
use weft_ports::{Clock, ProjectStore, StorageStore};

use crate::side_by_side::each_team;
use crate::state::{AppState, Stores};

/// How often they are looked for.
pub const LOOK_EVERY: Duration = Duration::from_secs(600);

/// The longest one pass waits on one team's bucket, for all it asks of it.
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
        async move {
            let late = |_| Err(format!("its bucket took longer than {} s", each.as_secs()));
            tokio::time::timeout(each, of_a_bucket(&state, &team, &projects)).await.unwrap_or_else(late)
        }
    });
    for (team, came_to) in looked.await {
        if let Err(error) = came_to {
            tracing::warn!(%team, error, "a team's builds of gone previews are left in its bucket for the next pass");
        }
    }
}

/// The teams with a bucket for which something waits, each with its projects.
async fn wait_for_a_pass<S: Stores>(state: &AppState<S>) -> Result<TeamsProjects, String> {
    let connected = state.storage.connected().await.map_err(|e| e.to_string())?;
    let mut projects: TeamsProjects = connected.into_iter().map(|team| (team, Vec::new())).collect();
    for project in state.projects.all().await.map_err(|e| e.to_string())? {
        if let Some(its) = projects.get_mut(&project.team) {
            its.push(project.id);
        }
    }
    clearing(state).teams_waiting(projects).await.map_err(|e| e.to_string())
}

fn clearing<S: Stores>(state: &AppState<S>) -> Clearing<'_, S::Deployments, dyn Clock> {
    Clearing { deployments: &*state.deployments, clock: &*state.clock }
}

/// Clears `team`'s bucket of what waits of its `projects`.
async fn of_a_bucket<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    projects: &[ProjectId],
) -> Result<(), String> {
    let clearing = clearing(state);
    let gone = clearing.waiting(projects).await.map_err(|e| e.to_string())?;
    if gone.is_empty() {
        // Another control plane's pass was here since.
        return Ok(());
    }
    let bucket = state.storage(team).open(&state.buckets).await.map_err(|e| e.to_string())?;
    match bucket {
        Some(bucket) => clearing.clear(&bucket, &gone).await.map_err(|e| e.to_string()),
        // Disconnected since.
        None => Ok(()),
    }
}

#[cfg(test)]
#[path = "gone_builds_tests.rs"]
mod tests;
