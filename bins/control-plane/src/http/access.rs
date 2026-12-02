//! `access.show`, `access.allow`, `access.deny` and `access.protect_production` (decision 0019): who may open
//! a project's previews, and whether production asks for sign-in too. Routers get the change with their next
//! routing table, within seconds, and check it on every request.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use weft_contracts::{AccessView, ChangeAccess, ErrorCode, ProtectProduction};
use weft_domain::{Grantee, Project};

use super::failure::Failure;
use crate::state::{AppState, Stores};

fn view(project: &Project) -> AccessView {
    AccessView {
        project: project.name.to_string(),
        allowed: project.access.grantees().iter().map(ToString::to_string).collect(),
        protect_production: project.access.protect_production,
    }
}

pub(super) async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Path(name): Path<String>,
) -> Result<Json<AccessView>, Failure> {
    Ok(Json(view(&state.projects().get(&state.team, &name).await?)))
}

pub(super) async fn allow<S: Stores>(
    State(state): State<AppState<S>>,
    Path(name): Path<String>,
    body: Result<Json<ChangeAccess>, JsonRejection>,
) -> Result<Json<AccessView>, Failure> {
    let Json(input) = body?;
    let who = Grantee::parse(&input.who).map_err(weft_application::ProjectError::from)?;
    let project = state
        .projects()
        .change_access(&state.team, &name, |policy| {
            policy.allow(&who);
        })
        .await?;
    Ok(Json(view(&project)))
}

pub(super) async fn deny<S: Stores>(
    State(state): State<AppState<S>>,
    Path(name): Path<String>,
    body: Result<Json<ChangeAccess>, JsonRejection>,
) -> Result<Json<AccessView>, Failure> {
    let Json(input) = body?;
    let who = Grantee::parse(&input.who).map_err(weft_application::ProjectError::from)?;
    let project = state
        .projects()
        .change_access(&state.team, &name, |policy| {
            policy.deny(&who);
        })
        .await?;
    Ok(Json(view(&project)))
}

pub(super) async fn protect_production<S: Stores>(
    State(state): State<AppState<S>>,
    Path(name): Path<String>,
    body: Result<Json<ProtectProduction>, JsonRejection>,
) -> Result<Json<AccessView>, Failure> {
    let Json(input) = body?;
    let protect = match input.protect.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "yes" => true,
        "off" | "false" | "no" => false,
        other => {
            return Err(Failure::new(ErrorCode::InvalidInput, format!("`{other}` is not on or off")));
        }
    };
    let project = state
        .projects()
        .change_access(&state.team, &name, |policy| {
            policy.protect_production = protect;
        })
        .await?;
    Ok(Json(view(&project)))
}
