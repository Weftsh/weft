//! `env.list`, `env.set`, `env.unset`, `env.pull`. Values come in on `set` and go out on `pull` only.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use weft_contracts::{EnvChanged, EnvList, EnvValues, EnvVarView, ErrorCode, SetEnv};
use weft_domain::EnvTarget;

use super::failure::Failure;
use crate::state::{AppState, Stores};

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Path(name): Path<String>,
) -> Result<Json<EnvList>, Failure> {
    let project = state.projects().get(&state.team, &name).await?;
    let variables = state
        .env_vars()
        .list(&project.id)
        .await?
        .into_iter()
        .map(|listing| EnvVarView {
            name: listing.name.to_string(),
            environments: listing.targets.iter().map(ToString::to_string).collect(),
            updated_at: listing.updated_at.as_millis(),
        })
        .collect();
    Ok(Json(EnvList { variables }))
}

pub(super) async fn set<S: Stores>(
    State(state): State<AppState<S>>,
    Path((name, key)): Path<(String, String)>,
    body: Result<Json<SetEnv>, JsonRejection>,
) -> Result<Json<EnvChanged>, Failure> {
    let Json(input) = body?;
    let project = state.projects().get(&state.team, &name).await?;
    let targets = input.environments.unwrap_or_default();
    let (key, targets) = state.env_vars().set(&project.id, &key, &input.value, &targets).await?;
    Ok(Json(EnvChanged {
        name: key.to_string(),
        environments: targets.iter().map(ToString::to_string).collect(),
        removed: None,
    }))
}

pub(super) async fn unset<S: Stores>(
    State(state): State<AppState<S>>,
    Path((name, key)): Path<(String, String)>,
) -> Result<Json<EnvChanged>, Failure> {
    let project = state.projects().get(&state.team, &name).await?;
    let removed = state.env_vars().unset(&project.id, &key).await?;
    Ok(Json(EnvChanged { name: key, environments: Vec::new(), removed: Some(removed) }))
}

pub(super) async fn pull<S: Stores>(
    State(state): State<AppState<S>>,
    Path((name, environment)): Path<(String, String)>,
) -> Result<Json<EnvValues>, Failure> {
    let target =
        EnvTarget::parse(&environment).map_err(|e| Failure::new(ErrorCode::InvalidInput, e.to_string()))?;
    let project = state.projects().get(&state.team, &name).await?;
    let values = state.env_vars().values(&project.id, target).await?;
    Ok(Json(EnvValues { environment: target.to_string(), values }))
}
