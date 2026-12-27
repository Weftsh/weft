//! `metrics.get`, and the agent route that feeds it (`POST /v1/agent/metrics`, decision 0054).

use std::collections::{BTreeMap, BTreeSet};

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, Query, State};
use serde::Deserialize;
use weft_adapter_postgres::ProjectMetrics;
use weft_application::{DeployError, Metrics, ProjectError, metrics};
use weft_contracts::{ErrorCode, FullestView, MetricBatch, MetricsView, MinuteView};
use weft_domain::{EnvTarget, Project, ProjectId, ProjectSlug, Revision, RevisionId, routed_as};
use weft_ports::{Clock, DeploymentStore, MetricRow};

use super::Team;
use super::agent::unavailable;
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
    let slug = ProjectSlug::parse(&name).map_err(|_| ProjectError::NotFound(name.clone()))?;
    let now = state.clock.now();
    let since = metrics::since(query.minutes, now);
    let asked = query.deployment.as_deref();
    let revision = asked.and_then(|id| RevisionId::parse(id).ok());
    let read = S::project_metrics(&state, &team, &slug, revision.as_ref(), since).await;
    let Some(read) = read.map_err(unavailable)? else { return Err(ProjectError::NotFound(name).into()) };
    if let Some(id) = asked.filter(|_| !read.known) {
        return Err(Failure::new(ErrorCode::NotFound, format!("no deployment {id} in this project")));
    }
    let ProjectMetrics { rows, production, ready, .. } = read;
    let read = metrics::Read::of(rows, now);
    let (fullest_production, fullest_previews) = fullest(&read, production.as_ref(), &ready);
    let minutes = read.minutes.into_iter().map(|m| MinuteView { at: m.at, totals: m.totals }).collect();
    Ok(Json(MetricsView { minutes, fullest_production, fullest_previews }))
}

/// The fullest instance of what production serves now, the deployment `live`, and that of the other deployments routed
/// now, by the newest `ready` one of each branch.
fn fullest(
    read: &metrics::Read,
    live: Option<&RevisionId>,
    ready: &[Revision],
) -> (Option<FullestView>, Option<FullestView>) {
    let named: BTreeSet<&str> = [EnvTarget::Production, EnvTarget::Preview]
        .into_iter()
        .flat_map(|app| routed_as(app, live, ready))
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
    (production, previews)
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
    let ours = state.projects().list(&agent.team).await?;
    let named = batch.minutes.iter().filter_map(|minute| pair(&minute.project, &minute.revision));
    let known = known_deployments(&state, &ours, named).await?;
    let mut by_project: BTreeMap<ProjectId, Vec<MetricRow>> = BTreeMap::new();
    for minute in batch.minutes {
        let named = pair(&minute.project, &minute.revision).filter(|pair| known.contains(pair));
        let Some((project, revision)) = named else { continue };
        by_project.entry(project).or_default().push(MetricRow {
            revision: revision.to_string(),
            server: batch.server.to_string(),
            minute: minute.minute,
            totals: minute.totals,
        });
    }
    let metrics = Metrics { store: &*state.metrics };
    let mut kept = 0;
    for (project, rows) in by_project {
        kept += metrics.record(&project, rows, state.clock.now()).await?;
    }
    Ok(Json(serde_json::json!({ "kept": kept })))
}

/// The project and the deployment that a line of a server's report names, where both are ids.
pub(super) fn pair(project: &str, revision: &str) -> Option<(ProjectId, RevisionId)> {
    ProjectId::parse(project).ok().zip(RevisionId::parse(revision).ok())
}

/// Those of `named` that are one of the projects `ours` and a deployment of that project, asked of the store once
/// however many projects and deployments a server's report names.
pub(super) async fn known_deployments<S: Stores>(
    state: &AppState<S>,
    ours: &[Project],
    named: impl Iterator<Item = (ProjectId, RevisionId)>,
) -> Result<BTreeSet<(ProjectId, RevisionId)>, Failure> {
    let ours: BTreeSet<&ProjectId> = ours.iter().map(|project| &project.id).collect();
    let named = named.filter(|(project, _)| ours.contains(project)).collect();
    Ok(state.deployments.known(&named).await.map_err(DeployError::from)?)
}
