//! Reading all that `metrics.get` shows of one project (decision 0265): in Postgres in one statement, in memory store by
//! store.

use weft_adapter_postgres::ProjectMetrics;
use weft_domain::{ProjectSlug, RevisionId, TeamId};
use weft_ports::{DeploymentStore, MetricStore, ProjectStore};

use crate::state::AppState;
use crate::stores::{InMemory, Postgres};

pub trait ReadProjectMetrics: Sized {
    /// The minutes of `team`'s project called `name` since `since`, of `deployment` or of all, and what is routed of the
    /// project. None where the team has no such project.
    fn project_metrics(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
        deployment: Option<&RevisionId>,
        since: u64,
    ) -> impl Future<Output = Result<Option<ProjectMetrics>, String>> + Send
    where
        Self: crate::stores::Stores;
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl ReadProjectMetrics for Postgres {
    async fn project_metrics(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
        deployment: Option<&RevisionId>,
        since: u64,
    ) -> Result<Option<ProjectMetrics>, String> {
        state.metrics.project_metrics(team, name, deployment, since).await.map_err(said)
    }
}

impl ReadProjectMetrics for InMemory {
    async fn project_metrics(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
        deployment: Option<&RevisionId>,
        since: u64,
    ) -> Result<Option<ProjectMetrics>, String> {
        let Some(project) = state.projects.find(team, name).await.map_err(said)? else { return Ok(None) };
        let known = match deployment {
            Some(id) => state.deployments.revision(&project.id, id).await.map_err(said)?.is_some(),
            None => false,
        };
        let of = deployment.map(RevisionId::as_str);
        let rows = state.metrics.read(&project.id, of, since).await.map_err(said)?;
        let routed = state.deployments.routed(&[project.id]).await.map_err(said)?.pop();
        let (production, ready) = routed.map(|of| (of.production, of.ready)).unwrap_or_default();
        Ok(Some(ProjectMetrics { rows, known, production, ready }))
    }
}
