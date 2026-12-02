//! `deployments.create`, `deployments.list`, `deployments.promote`, `projects.rollback`.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use weft_contracts::{DeploymentView, StartDeploy};
use weft_domain::{Project, RevisionId};
use weft_ports::{DeploymentStore, ProjectStore};

use super::failure::Failure;
use crate::state::{AppState, PRODUCTION_BRANCH};

pub(super) async fn start<P: ProjectStore + 'static, D: DeploymentStore + 'static>(
    State(state): State<AppState<P, D>>,
    Path(name): Path<String>,
    body: Bytes,
) -> Result<(StatusCode, Json<DeploymentView>), Failure> {
    // An empty body deploys the production branch.
    let input: StartDeploy = if body.is_empty() {
        StartDeploy::default()
    } else {
        serde_json::from_slice(&body).map_err(|e| {
            Failure::new(weft_contracts::ErrorCode::InvalidInput, format!("invalid deploy request: {e}"))
        })?
    };
    let project = state.projects().get(&state.team, &name).await?;
    let branch = input.branch.unwrap_or_else(|| PRODUCTION_BRANCH.to_owned());
    let revision = state.deployments().start(&project, &branch, input.commit).await?;
    Ok((StatusCode::ACCEPTED, Json(DeploymentView::of(&project, &revision, false, &state.domains))))
}

pub(super) async fn list<P: ProjectStore + 'static, D: DeploymentStore + 'static>(
    State(state): State<AppState<P, D>>,
    Path(name): Path<String>,
) -> Result<Json<Vec<DeploymentView>>, Failure> {
    let project = state.projects().get(&state.team, &name).await?;
    Ok(Json(views(&state, &project).await?))
}

pub(super) async fn promote<P: ProjectStore + 'static, D: DeploymentStore + 'static>(
    State(state): State<AppState<P, D>>,
    Path((name, id)): Path<(String, String)>,
) -> Result<Json<DeploymentView>, Failure> {
    let project = state.projects().get(&state.team, &name).await?;
    let id = RevisionId::parse(&id).map_err(|_| unknown(&id))?;
    state.deployments().promote(&project.id, &id).await?;
    live(&state, &project).await
}

pub(super) async fn rollback<P: ProjectStore + 'static, D: DeploymentStore + 'static>(
    State(state): State<AppState<P, D>>,
    Path(name): Path<String>,
) -> Result<Json<DeploymentView>, Failure> {
    let project = state.projects().get(&state.team, &name).await?;
    state.deployments().rollback(&project.id).await?;
    live(&state, &project).await
}

/// The deployment production serves now.
async fn live<P: ProjectStore, D: DeploymentStore>(
    state: &AppState<P, D>,
    project: &Project,
) -> Result<Json<DeploymentView>, Failure> {
    let all = views(state, project).await?;
    let current = all.into_iter().find(|d| d.production).ok_or_else(|| unknown("production"))?;
    Ok(Json(current))
}

async fn views<P: ProjectStore, D: DeploymentStore>(
    state: &AppState<P, D>,
    project: &Project,
) -> Result<Vec<DeploymentView>, Failure> {
    let list = state.deployments().list(&project.id).await?;
    Ok(list
        .revisions
        .iter()
        .map(|r| DeploymentView::of(project, r, list.production.as_ref() == Some(&r.id), &state.domains))
        .collect())
}

fn unknown(id: &str) -> Failure {
    Failure::new(weft_contracts::ErrorCode::NotFound, format!("no deployment {id} in this project"))
}
