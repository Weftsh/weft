//! `metrics.get`, and the agent route that feeds it (`POST /v1/agent/metrics`, decision 0054).

use std::collections::{BTreeMap, BTreeSet};

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, Query, State};
use serde::Deserialize;
use weft_application::Metrics;
use weft_contracts::{ErrorCode, MetricBatch, MetricsView, MinuteView};
use weft_domain::{ProjectId, RevisionId};
use weft_ports::{Clock, MetricRow};

use super::Team;
use super::agent_caller::AgentCaller;
use super::failure::Failure;
use crate::state::{AppState, Stores};

#[derive(Debug, Deserialize)]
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
    let minutes = metrics.read(&project.id, revision.as_ref(), query.minutes, state.clock.now()).await?;
    let minutes = minutes.into_iter().map(|m| MinuteView { at: m.at, totals: m.totals }).collect();
    Ok(Json(MetricsView { minutes }))
}

/// Keeps an agent's minutes, grouped by project, each as from the server the agent runs on. Minutes of a
/// project that is not its team's (decision 0041), or of a revision that is not one of the project's
/// deployments, are not kept, so an agent cannot fill the store with made-up rows; the answer counts the
/// minutes that were.
pub(super) async fn record<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<MetricBatch>, JsonRejection>,
) -> Result<Json<serde_json::Value>, Failure> {
    let Json(batch) = body?;
    agent.as_server(&batch.server)?;
    let mut by_project: BTreeMap<String, Vec<MetricRow>> = BTreeMap::new();
    for minute in batch.minutes {
        by_project.entry(minute.project).or_default().push(MetricRow {
            revision: minute.revision,
            server: batch.server.clone(),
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
        let rows = of_its_deployments(&state, &project, rows).await?;
        kept += rows.len();
        metrics.record(&project, rows).await?;
    }
    Ok(Json(serde_json::json!({ "kept": kept })))
}

/// The rows whose revision is one of `project`'s deployments.
async fn of_its_deployments<S: Stores>(
    state: &AppState<S>,
    project: &ProjectId,
    rows: Vec<MetricRow>,
) -> Result<Vec<MetricRow>, Failure> {
    let mut known = BTreeSet::new();
    let revisions: BTreeSet<&str> = rows.iter().map(|row| row.revision.as_str()).collect();
    for revision in revisions {
        let Ok(id) = RevisionId::parse(revision) else { continue };
        if state.deployments().get(project, &id).await?.is_some() {
            known.insert(revision.to_owned());
        }
    }
    Ok(rows.into_iter().filter(|row| known.contains(&row.revision)).collect())
}
