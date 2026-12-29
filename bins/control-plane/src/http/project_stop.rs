//! `projects.stop` and `projects.start` (decision 1829): a team ends all of an app, and has it back as it was. Its servers
//! hear of both as of every change (`auth::require_token`), and stop or start its apps as they read their tables.

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Extension, Json, Router};
use weft_application::ProjectError;
use weft_contracts::{ErrorCode, ProjectView};
use weft_domain::{Caller, Stopping, TeamId, Through};
use weft_ports::ProjectStore as _;

use super::Team;
use super::abuse::refuse_taken_down;
use super::failure::Failure;
use crate::audit;
use crate::scopes::ONLY_A_PERSON_STOPS;
use crate::state::{AppState, Stores};

/// Both operations' routes, merged into the API's under its token and idempotency checks.
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/projects/{name}/stop", post(stop::<S>))
        .route("/v1/projects/{name}/start", post(start::<S>))
}

/// Stopped once more it stays as it is, but for a deploy that was to start it, which then does not.
async fn stop<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    through: Option<Extension<Through>>,
    Path(name): Path<String>,
) -> Result<Json<ProjectView>, Failure> {
    a_person(&caller)?;
    let project = state.projects().get(&team, &name).await?;
    let by = audit::by(&caller, through.as_deref());
    match S::stop_project(&state, &team, &project.name, &by).await.map_err(unavailable)? {
        Stopping::NoProject => Err(ProjectError::NotFound(name).into()),
        Stopping::Again(_) | Stopping::Stopped(_) => shown(&state, &team, &name, &caller).await,
    }
}

/// One that is not stopped is answered as it stands. One that is taken down stays stopped: put back, it is its team's to
/// start.
async fn start<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    Path(name): Path<String>,
) -> Result<Json<ProjectView>, Failure> {
    a_person(&caller)?;
    let project = state.projects().get(&team, &name).await?;
    refuse_taken_down(&state, &project).await?;
    state.projects.start(&project.id).await.map_err(unavailable)?;
    shown(&state, &team, &name, &caller).await
}

/// Guarded as production's, as every operation on a project's path is; but no agent token does either, also one that
/// reaches production.
fn a_person(caller: &Caller) -> Result<(), Failure> {
    match caller {
        Caller::Operator | Caller::Member(_) => Ok(()),
        _ => Err(Failure::new(ErrorCode::Forbidden, ONLY_A_PERSON_STOPS)),
    }
}

fn unavailable(error: impl std::fmt::Display) -> Failure {
    Failure::new(ErrorCode::Unavailable, format!("projects are unavailable right now: {error}"))
}

async fn shown<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    name: &str,
    caller: &Caller,
) -> Result<Json<ProjectView>, Failure> {
    Ok(Json(super::project_list::one(state, team, name, caller).await?))
}

#[cfg(test)]
#[path = "project_stop_tests.rs"]
mod tests;
