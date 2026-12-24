//! `metrics.get`, and the agent route that feeds it (`POST /v1/agent/metrics`, decision 0054).

use std::collections::{BTreeMap, BTreeSet};

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, Query, State};
use serde::Deserialize;
use weft_application::{DeployError, Metrics, metrics};
use weft_contracts::{ErrorCode, FullestView, MetricBatch, MetricsView, MinuteView};
use weft_domain::{EnvTarget, ProjectId, RevisionId, routed_as};
use weft_ports::{Clock, DeploymentStore, MetricRow};

use super::Team;
use super::agent_caller::AgentCaller;
use super::failure::Failure;
use crate::state::{AppState, Stores};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MetricsQuery {
    deployment: Option<String>,
    minutes: Option<u64>,
}

/// The project's last minutes, of one deployment of it or of all. A deployment of another project is not
/// found, whatever is kept under its id.
pub(super) async fn get<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    Query(query): Query<MetricsQuery>,
) -> Result<Json<MetricsView>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let revision = match &query.deployment {
        None => None,
        Some(id) => {
            let unknown = || Failure::new(ErrorCode::NotFound, format!("no deployment {id} in this project"));
            let revision = RevisionId::parse(id).map_err(|_| unknown())?;
            state.deployments().get(&project.id, &revision).await?.ok_or_else(unknown)?;
            Some(revision)
        }
    };
    let metrics = Metrics { store: &*state.metrics };
    let read = metrics.read(&project.id, revision.as_ref(), query.minutes, state.clock.now()).await?;
    let (fullest_production, fullest_previews) = fullest(&state, &project.id, &read).await?;
    let minutes = read.minutes.into_iter().map(|m| MinuteView { at: m.at, totals: m.totals }).collect();
    Ok(Json(MetricsView { minutes, fullest_production, fullest_previews }))
}

/// The fullest instance of what production serves now, and that of the other deployments routed now. What is routed is
/// asked only where a server measured one.
async fn fullest<S: Stores>(
    state: &AppState<S>,
    project: &ProjectId,
    read: &metrics::Read,
) -> Result<(Option<FullestView>, Option<FullestView>), Failure> {
    if !read.measured() {
        return Ok((None, None));
    }
    let routed = state.deployments.routed(std::slice::from_ref(project)).await.map_err(DeployError::from)?;
    let Some(routed) = routed.first() else { return Ok((None, None)) };
    let live = routed.production.as_ref();
    let named: BTreeSet<&str> = [EnvTarget::Production, EnvTarget::Preview]
        .into_iter()
        .flat_map(|app| routed_as(app, live, &routed.ready))
        .map(|revision| revision.id.as_str())
        .collect();
    let live = live.map(RevisionId::as_str);
    let view = |found: metrics::Fullest| FullestView {
        used_mb: found.held.used_mb,
        limit_mb: found.held.limit_mb,
        at: found.at,
    };
    let production = read.fullest(|id| live == Some(id)).map(view);
    let previews = read.fullest(|id| live != Some(id) && named.contains(id)).map(view);
    Ok((production, previews))
}

/// Keeps an agent's minutes, grouped by project, each as from the server the agent runs on. Minutes of a
/// project that is not its team's (decision 0041), or of a revision that is not one of the project's
/// deployments, or whose time is not of the last day by this clock, are not kept, so an agent cannot fill the store with
/// made-up rows nor have true ones forgotten; the answer counts the minutes that were.
pub(super) async fn record<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<MetricBatch>, JsonRejection>,
) -> Result<Json<serde_json::Value>, Failure> {
    let Json(batch) = body?;
    agent.as_server(&batch.server)?;
    let mut by_project: BTreeMap<String, Vec<MetricRow>> = BTreeMap::new();
    for minute in batch.minutes {
        by_project.entry(minute.project.into()).or_default().push(MetricRow {
            revision: minute.revision.into(),
            server: batch.server.to_string(),
            minute: minute.minute,
            totals: minute.totals,
        });
    }
    let ours = state.projects().list(&agent.team).await?;
    let metrics = Metrics { store: &*state.metrics };
    let mut kept = 0;
    for (project, rows) in by_project {
        let Some(project) = ProjectId::parse(&project).ok().filter(|id| ours.iter().any(|p| p.id == *id))
        else {
            continue;
        };
        let known = known_deployments(&state, &project, rows.iter().map(|row| row.revision.as_str())).await?;
        let rows: Vec<MetricRow> = rows.into_iter().filter(|row| known.contains(&row.revision)).collect();
        kept += metrics.record(&project, rows, state.clock.now()).await?;
    }
    Ok(Json(serde_json::json!({ "kept": kept })))
}

/// The revisions among `revisions` that are deployments of `project`, asked of the store once however many a server
/// names.
pub(super) async fn known_deployments<S: Stores>(
    state: &AppState<S>,
    project: &ProjectId,
    revisions: impl Iterator<Item = &str>,
) -> Result<BTreeSet<String>, Failure> {
    let named: BTreeSet<RevisionId> = revisions.filter_map(|id| RevisionId::parse(id).ok()).collect();
    let known = state.deployments.known(project, &named).await.map_err(DeployError::from)?;
    Ok(known.iter().map(ToString::to_string).collect())
}
