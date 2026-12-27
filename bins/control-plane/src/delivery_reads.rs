//! Reading what a server's claim for background jobs looks at (decisions 0057 and 0265): in Postgres in one statement,
//! in memory store by store.

use weft_adapter_postgres::DeliveryLook;
use weft_domain::{EnvTarget, ProjectId, ServerId, TeamId};
use weft_ports::{AbuseStore, BackgroundJobStore, ProjectStore, ServerStore};

use crate::state::AppState;
use crate::stores::{InMemory, Postgres};

pub trait ReadDeliveries: Sized {
    /// The projects of `team` whose jobs `server` delivers, and when the next of those is to be claimed. The jobs of a
    /// project taken down wait, spending no attempt, until the operator restores it (decision 0089).
    fn delivery_look(
        state: &AppState<Self>,
        team: &TeamId,
        server: &ServerId,
    ) -> impl Future<Output = Result<DeliveryLook, String>> + Send
    where
        Self: crate::stores::Stores;
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl ReadDeliveries for Postgres {
    async fn delivery_look(
        state: &AppState<Self>,
        team: &TeamId,
        server: &ServerId,
    ) -> Result<DeliveryLook, String> {
        state.background_jobs.delivery_look(team, server).await.map_err(said)
    }
}

impl ReadDeliveries for InMemory {
    async fn delivery_look(
        state: &AppState<Self>,
        team: &TeamId,
        server: &ServerId,
    ) -> Result<DeliveryLook, String> {
        let mut projects = state.projects.list(team).await.map_err(said)?;
        let ids = |projects: &[weft_domain::Project]| -> Vec<ProjectId> {
            projects.iter().map(|project| project.id.clone()).collect()
        };
        let all = ids(&projects);
        let down = state.reports.taken_down_of(&all).await.map_err(said)?;
        let mut placed = state.servers.placements_of(&all).await.map_err(said)?;
        placed.retain(|at| at.server == *server && at.environment == EnvTarget::Production);
        projects.retain(|project| {
            placed.iter().any(|at| at.project == project.id) && !down.iter().any(|t| t.project == project.id)
        });
        let next = state.background_jobs.next_due(&ids(&projects)).await.map_err(said)?;
        Ok(DeliveryLook { projects, next })
    }
}
