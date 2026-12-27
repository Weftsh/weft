//! What each server's apps wrote to its disk (decision 0082): the agent route that keeps it (`POST /v1/agent/disk`),
//! and what each deployment reads of it.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, State};
use weft_contracts::DiskReport;
use weft_domain::{DiskWrites, ProjectId, Timestamp};
use weft_ports::{Clock, DiskWriteStore, DiskWriteStoreError};

use super::agent_caller::AgentCaller;
use super::failure::Failure;
use super::metrics::{known_deployments, pair};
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
    let ours = state.projects().list(&agent.team).await?;
    let named = report.apps.iter().filter_map(|app| pair(&app.project, &app.revision));
    let known = known_deployments(&state, &ours, named).await?;
    let mut by_project: BTreeMap<ProjectId, Vec<(String, DiskWrites)>> = BTreeMap::new();
    for app in report.apps {
        let named = pair(&app.project, &app.revision).filter(|pair| known.contains(pair));
        let Some((project, revision)) = named else { continue };
        by_project.entry(project).or_default().push((revision.to_string(), app.writes));
    }
    let now = state.clock.now().as_millis();
    let mut kept = 0;
    for (project, measured) in by_project {
        kept += measured.len();
        state.disk_writes.record(&project, &report.server, measured, now).await?;
    }
    Ok(Json(serde_json::json!({ "kept": kept })))
}

/// Since when a server's measures still hold at `now`.
pub(super) fn since(now: Timestamp) -> Timestamp {
    Timestamp::from_millis(now.as_millis().saturating_sub(FRESH_MS))
}
