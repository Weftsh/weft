//! `projects.create`, `projects.list`, `projects.get`, `projects.update`.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use weft_application::NewProject;
use weft_contracts::{CreateProject, ProjectView, UpdateProject};

use super::Team;
use super::failure::Failure;
use crate::state::{AppState, Stores};

pub(super) async fn create<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Result<Json<CreateProject>, JsonRejection>,
) -> Result<(StatusCode, Json<ProjectView>), Failure> {
    let Json(input) = body?;
    let new = NewProject { name: input.name, repo: input.repo, root_directory: input.root_directory };
    let project = state.projects().create(&team, &new).await?;
    Ok((StatusCode::CREATED, Json(ProjectView::of(&project, &state.domains.platform))))
}

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<Vec<ProjectView>>, Failure> {
    let projects = state.projects().list(&team).await?;
    Ok(Json(projects.iter().map(|p| ProjectView::of(p, &state.domains.platform)).collect()))
}

pub(super) async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<ProjectView>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    Ok(Json(ProjectView::of(&project, &state.domains.platform)))
}

pub(super) async fn update<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<UpdateProject>, JsonRejection>,
) -> Result<Json<ProjectView>, Failure> {
    let Json(input) = body?;
    let project = match input.root_directory {
        Some(root) => state.projects().set_root(&team, &name, &root).await?,
        None => state.projects().get(&team, &name).await?,
    };
    Ok(Json(ProjectView::of(&project, &state.domains.platform)))
}
