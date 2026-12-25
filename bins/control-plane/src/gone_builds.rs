//! The builds and caches of deployments that are gone leave their teams' buckets (decision 0258; `SweepReads` to
//! `SweepNotes` of `specs/tla/PreviewRemoval.tla`). Every control plane looks as it starts and every ten minutes; two at
//! once delete the same things once, since deleting what is gone changes nothing, and note one pass. Each team's go apart
//! from every other's, and one whose bucket fails or keeps the pass waiting is left for the next. A team with no bucket is
//! not looked at: what is in one it disconnected stays there, until it connects it again.

use std::time::Duration;

use weft_application::bucket_clearing::Clearing;
use weft_domain::{ProjectId, TeamId};
use weft_ports::{Clock, StorageStore};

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
    let teams = state.storage.connected().await.unwrap_or_else(|error| {
        tracing::error!(%error, "could not look for teams whose buckets hold builds of gone previews");
        Vec::new()
    });
    let looked = each_team(teams, |team| {
        let state = state.clone();
        async move {
            let late = |_| Err(format!("its bucket took longer than {} s", each.as_secs()));
            tokio::time::timeout(each, of_a_bucket(&state, &team)).await.unwrap_or_else(late)
        }
    });
    for (team, came_to) in looked.await {
        if let Err(error) = came_to {
            tracing::warn!(%team, error, "a team's builds of gone previews are left in its bucket for the next pass");
        }
    }
}

/// Opens `team`'s bucket only where something waits for it.
async fn of_a_bucket<S: Stores>(state: &AppState<S>, team: &TeamId) -> Result<(), String> {
    let projects = state.projects().list(team).await.map_err(|e| e.to_string())?;
    let projects: Vec<ProjectId> = projects.into_iter().map(|project| project.id).collect();
    let clearing: Clearing<'_, S::Deployments, dyn Clock> =
        Clearing { deployments: &*state.deployments, clock: &*state.clock };
    let gone = clearing.waiting(&projects).await.map_err(|e| e.to_string())?;
    if gone.is_empty() {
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
