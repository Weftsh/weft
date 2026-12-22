//! What each server's apps wrote to its disk (decision 0082): the agent route that keeps it (`POST /v1/agent/disk`),
//! and what each deployment reads of it.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, State};
use weft_contracts::DiskReport;
use weft_domain::{DiskWrites, ProjectId};
use weft_ports::{Clock, DiskWriteStore, DiskWriteStoreError};

use super::agent_caller::AgentCaller;
use super::failure::Failure;
use super::metrics::known_deployments;
use crate::state::{AppState, Stores};

/// How long a server's word on its apps holds: twice how often an agent sends all it has.
pub(super) const FRESH_MS: u64 = 10 * 60_000;

impl From<DiskWriteStoreError> for Failure {
    fn from(error: DiskWriteStoreError) -> Self {
        Self::new(weft_contracts::ErrorCode::Unavailable, error.to_string())
    }
}

/// Keeps an agent's measures, each as from the server it runs on, in place of what that server sent before. A
/// measure of a project that is not its team's (decision 0041), or of a revision that is not one of the project's
/// deployments, is not kept; the answer counts those that were.
pub(super) async fn record<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<DiskReport>, JsonRejection>,
) -> Result<Json<serde_json::Value>, Failure> {
    let Json(report) = body?;
    agent.as_server(&report.server)?;
    let mut by_project: BTreeMap<String, Vec<(String, DiskWrites)>> = BTreeMap::new();
    for app in report.apps {
        by_project.entry(app.project.into()).or_default().push((app.revision.into(), app.writes));
    }
    let ours = state.projects().list(&agent.team).await?;
    let now = state.clock.now().as_millis();
    let mut kept = 0;
    for (project, measured) in by_project {
        let Some(project) = ProjectId::parse(&project).ok().filter(|id| ours.iter().any(|p| p.id == *id))
        else {
            continue;
        };
        let known = known_deployments(&state, &project, measured.iter().map(|(r, _)| r.as_str())).await?;
        let measured: Vec<_> =
            measured.into_iter().filter(|(revision, _)| known.contains(revision)).collect();
        kept += measured.len();
        state.disk_writes.record(&project, &report.server, measured, now).await?;
    }
    Ok(Json(serde_json::json!({ "kept": kept })))
}

/// What each of `project`'s deployments wrote to its servers' disks, by the measures still fresh.
pub(super) async fn writes_of<S: Stores>(
    state: &AppState<S>,
    project: &ProjectId,
) -> Result<BTreeMap<String, DiskWrites>, Failure> {
    let since = state.clock.now().as_millis().saturating_sub(FRESH_MS);
    Ok(state.disk_writes.read(project, since).await?)
}
