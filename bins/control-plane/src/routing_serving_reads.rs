//! Reading what a team's apps serve, for its servers' routing tables (decision 0265): in Postgres in one statement, in
//! memory store by store.

use weft_adapter_postgres::RoutingServing;
use weft_domain::{ProjectId, TeamId, Timestamp};
use weft_ports::{AppStateStore, DeploymentStore, ProjectStore, PublishedNameStore, SpreadStore};

use crate::state::AppState;
use crate::stores::{InMemory, Postgres};

pub trait ReadRoutingServing: Sized {
    /// What `projects`, of `team`, serve, with what the team's servers said of their apps since `since`, where any
    /// production of the team's spreads.
    fn routing_serving(
        state: &AppState<Self>,
        team: &TeamId,
        projects: &[ProjectId],
        since: Timestamp,
    ) -> impl Future<Output = Result<RoutingServing, String>> + Send
    where
        Self: crate::stores::Stores;
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl ReadRoutingServing for Postgres {
    async fn routing_serving(
        state: &AppState<Self>,
        team: &TeamId,
        projects: &[ProjectId],
        since: Timestamp,
    ) -> Result<RoutingServing, String> {
        state.deployments.routing_serving(team, projects, since).await.map_err(said)
    }
}

impl ReadRoutingServing for InMemory {
    async fn routing_serving(
        state: &AppState<Self>,
        team: &TeamId,
        projects: &[ProjectId],
        since: Timestamp,
    ) -> Result<RoutingServing, String> {
        let all: Vec<ProjectId> =
            state.projects.list(team).await.map_err(said)?.into_iter().map(|project| project.id).collect();
        let spreads = state.servers.spreads_of(&all).await.map_err(said)?;
        let words = if spreads.is_empty() {
            Vec::new()
        } else {
            state.app_states.read(team, since).await.map_err(said)?
        };
        Ok(RoutingServing {
            routed: state.deployments.routed(projects).await.map_err(said)?,
            names: state.servers.published_names_of(team).await.map_err(said)?,
            words,
        })
    }
}
