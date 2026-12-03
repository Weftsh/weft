//! `projects.create`, `projects.list`, `projects.get`, `projects.update`.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use weft_application::NewProject;
use weft_contracts::{CreateProject, DeploymentView, ProjectView, UpdateProject};
use weft_domain::{Project, ProjectId};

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
    Ok(Json(standing(&state, &projects).await?))
}

pub(super) async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<ProjectView>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    Ok(Json(one(&state, project).await?))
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
    Ok(Json(one(&state, project).await?))
}

async fn one<S: Stores>(state: &AppState<S>, project: Project) -> Result<ProjectView, Failure> {
    let mut views = standing(state, std::slice::from_ref(&project)).await?;
    Ok(views.pop().unwrap_or_else(|| ProjectView::of(&project, &state.domains.platform)))
}

/// The views of `projects`, each with where it stands: the deployment production serves, and the newest when it is
/// another (a build under way, one that failed, a preview). One read of the store for all of them.
async fn standing<S: Stores>(state: &AppState<S>, projects: &[Project]) -> Result<Vec<ProjectView>, Failure> {
    let ids: Vec<ProjectId> = projects.iter().map(|p| p.id.clone()).collect();
    let stands = state.deployments().standing(&ids).await?;
    let mut views = Vec::with_capacity(projects.len());
    for (project, stands) in projects.iter().zip(stands) {
        let serving = stands.production.as_ref().map(|r| r.id.clone());
        let mut view = ProjectView::of(project, &state.domains.platform);
        view.production =
            stands.production.as_ref().map(|r| DeploymentView::of(project, r, true, &state.domains));
        if let Some(newest) = stands.newest.filter(|r| Some(&r.id) != serving.as_ref()) {
            let mut shown = DeploymentView::of(project, &newest, false, &state.domains);
            shown.waits = super::deployments::waits(state, project, &newest).await?;
            view.newest = Some(shown);
        }
        views.push(view);
    }
    Ok(views)
}
