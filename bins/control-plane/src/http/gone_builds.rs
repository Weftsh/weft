//! Which of the builds a server holds are gone (`POST /v1/agent/builds/gone`, decision 1000): the server deletes them.

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, State};
use weft_application::DeployError;
use weft_contracts::gone_builds::{GoneBuilds, HeldBuild, HeldBuilds};
use weft_domain::{ProjectId, RevisionId};
use weft_ports::DeploymentStore;

use super::agent_caller::AgentCaller;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// Answers those of the builds a server names that were removed and that production does not keep. Whose they are comes
/// from the key the call carries: another team's, and one that there is not, are left out alike.
pub(super) async fn gone<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<HeldBuilds>, JsonRejection>,
) -> Result<Json<GoneBuilds>, Failure> {
    let Json(held) = body?;
    agent.as_server(&held.server)?;
    let ours = state.projects().list(&agent.team).await?;
    let ours: BTreeSet<ProjectId> = ours.into_iter().map(|project| project.id).collect();
    let id = |build: &HeldBuild| {
        let project = ProjectId::parse(&build.project).ok().filter(|project| ours.contains(project))?;
        Some((project, RevisionId::parse(&build.revision).ok()?))
    };
    let named: BTreeSet<_> = held.builds.iter().filter_map(id).collect();
    let gone = state.deployments.gone(&named).await.map_err(DeployError::from)?;
    let build = |(project, id): (ProjectId, RevisionId)| HeldBuild {
        project: project.as_str().into(),
        revision: id.as_str().into(),
    };
    Ok(Json(GoneBuilds { gone: gone.into_iter().map(build).collect() }))
}

#[cfg(test)]
#[path = "gone_builds_tests.rs"]
mod tests;
