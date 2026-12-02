//! `projects.create`, `projects.list`, `projects.get`.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use weft_application::NewProject;
use weft_contracts::{CreateProject, ProjectView};

use super::failure::Failure;
use crate::state::{AppState, Stores};

pub(super) async fn create<S: Stores>(
    State(state): State<AppState<S>>,
    body: Result<Json<CreateProject>, JsonRejection>,
) -> Result<(StatusCode, Json<ProjectView>), Failure> {
    let Json(input) = body?;
    let project =
        state.projects().create(&state.team, &NewProject { name: input.name, repo: input.repo }).await?;
    Ok((StatusCode::CREATED, Json(ProjectView::of(&project, &state.domains.platform))))
}

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
) -> Result<Json<Vec<ProjectView>>, Failure> {
    let projects = state.projects().list(&state.team).await?;
    Ok(Json(projects.iter().map(|p| ProjectView::of(p, &state.domains.platform)).collect()))
}

pub(super) async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Path(name): Path<String>,
) -> Result<Json<ProjectView>, Failure> {
    let project = state.projects().get(&state.team, &name).await?;
    Ok(Json(ProjectView::of(&project, &state.domains.platform)))
}
