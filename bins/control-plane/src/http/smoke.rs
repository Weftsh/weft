//! A preview's smoke test (decision 0084): the agent route that keeps how it answered (`POST /v1/agent/smoke-tests`),
//! and brings its pull requests' comment up to date with it.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, State};
use weft_contracts::{ErrorCode, SmokeReport};
use weft_domain::{ProjectId, RevisionId};

use super::agent_caller::AgentCaller;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// Keeps a server's word on how a preview answered, in place of any it kept before. The project must be the
/// server's team's (decision 0041) and the deployment a ready preview of it; anything else is refused, and nothing
/// is kept.
pub(super) async fn record<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<SmokeReport>, JsonRejection>,
) -> Result<Json<serde_json::Value>, Failure> {
    let Json(report) = body?;
    agent.as_server(&report.server)?;
    let unknown = || Failure::new(ErrorCode::NotFound, format!("no deployment {} here", report.revision));
    let project = ProjectId::parse(&report.project).map_err(|_| unknown())?;
    let revision = RevisionId::parse(&report.revision).map_err(|_| unknown())?;
    let ours = state.projects().by_id(&project).await?.filter(|found| found.team == agent.team);
    let Some(project) = ours else { return Err(unknown()) };
    let kept = state.deployments().record_smoke(&project.id, &revision, report.smoke).await?;
    state.tell_pull_requests(&project.id, &kept.branch);
    Ok(Json(serde_json::json!({ "revision": kept.id.to_string() })))
}
