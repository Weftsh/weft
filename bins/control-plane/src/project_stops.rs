//! Stopping a project (decision 1829): in Postgres in one transaction, in memory store by store.

use weft_domain::{ProjectSlug, Standing, Stopping, TeamId};
use weft_ports::{Clock, ServerStore};

use crate::state::AppState;
use crate::stores::{InMemory, Postgres};

/// Stops the team's project `name` in `by`'s name, and asks every server of the team to say when nothing of it runs.
pub trait StopProject: Sized {
    fn stop_project(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
        by: &str,
    ) -> impl Future<Output = Result<Stopping, String>> + Send
    where
        Self: crate::stores::Stores;
}

impl StopProject for Postgres {
    async fn stop_project(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
        by: &str,
    ) -> Result<Stopping, String> {
        state.projects.stop_project(team, name, by, state.clock.now()).await.map_err(|e| e.to_string())
    }
}

impl StopProject for InMemory {
    async fn stop_project(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
        by: &str,
    ) -> Result<Stopping, String> {
        let servers = state.servers.list(team).await.map_err(|e| e.to_string())?;
        let asked = servers.into_iter().filter(|s| s.standing != Standing::Retired).map(|s| s.id).collect();
        Ok(state.projects.stop_project(team, name, by, state.clock.now(), asked))
    }
}

#[cfg(test)]
#[path = "project_stops_tests.rs"]
mod tests;
