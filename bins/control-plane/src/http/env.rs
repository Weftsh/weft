//! `env.list`, `env.set`, `env.unset`, `env.pull`. Values come in on `set` and go out on `pull` only.

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use weft_contracts::{EnvChanged, EnvList, EnvValues, EnvVarView, ErrorCode, SetEnv, UnsetEnv};
use weft_domain::EnvTarget;

use super::Team;
use super::failure::Failure;
use crate::analytics::DryRun;
use crate::state::{AppState, Stores};

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<EnvList>, Failure> {
    let project = state.projects().get(&team, &name).await?;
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
    Team(team): Team,
    Path((name, key)): Path<(String, String)>,
    body: Result<Json<SetEnv>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(input) = body?;
    let project = state.projects().get(&team, &name).await?;
    let targets = input.environments.unwrap_or_default();
    let vars = state.env_vars();
    let set = if input.dry_run {
        vars.would_set(&project.id, &key, &input.value, &targets).await?
    } else {
        vars.set(&project.id, &key, &input.value, &targets).await?
    };
    let changed = EnvChanged {
        name: set.name.to_string(),
        environments: set.targets.iter().map(ToString::to_string).collect(),
        replaced: set.replaced.iter().map(ToString::to_string).collect(),
        removed: None,
        dry_run: input.dry_run,
    };
    Ok(answer(changed))
}

pub(super) async fn unset<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((name, key)): Path<(String, String)>,
    query: Result<Query<UnsetEnv>, QueryRejection>,
) -> Result<Response, Failure> {
    let Query(query) = query?;
    let project = state.projects().get(&team, &name).await?;
    let vars = state.env_vars();
    let removed = if query.dry_run {
        vars.would_unset(&project.id, &key).await?
    } else {
        vars.unset(&project.id, &key).await?
    };
    let changed = EnvChanged {
        name: key,
        environments: Vec::new(),
        replaced: Vec::new(),
        removed: Some(removed),
        dry_run: query.dry_run,
    };
    Ok(answer(changed))
}

/// The answer to a set or an unset; a dry run's is marked, so the audit trail writes it down as not done.
fn answer(changed: EnvChanged) -> Response {
    if changed.dry_run {
        (Extension(DryRun), Json(changed)).into_response()
    } else {
        Json(changed).into_response()
    }
}

pub(super) async fn pull<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((name, environment)): Path<(String, String)>,
) -> Result<Json<EnvValues>, Failure> {
    let target =
        EnvTarget::parse(&environment).map_err(|e| Failure::new(ErrorCode::InvalidInput, e.to_string()))?;
    let project = state.projects().get(&team, &name).await?;
    let values = state.env_vars().values(&project.id, target).await?;
    Ok(Json(EnvValues { environment: target.to_string(), values }))
}
