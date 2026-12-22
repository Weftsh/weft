//! `networks.*` (decision 0167): a team's private networks, whose projects reach each other at
//! `http://<project>.internal` and nothing else does that way. Routers get each change with their next routing
//! table, within seconds.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{delete, get, put};
use axum::{Json, Router};
use weft_application::networks::{Shown, on_or_off};
use weft_contracts::{
    AddToNetwork, CreateNetwork, ErrorCode, NetworkDeleted, NetworkView, PreviewsReachProduction,
};

use super::Team;
use super::failure::Failure;
use crate::analytics::removal;
use crate::state::{AppState, Stores};

/// The seven operations' routes, merged into the API's under its token and idempotency checks.
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/networks", get(list::<S>).post(create::<S>))
        .route("/v1/networks/{network}", get(show::<S>).delete(remove_network::<S>))
        .route("/v1/networks/{network}/projects", axum::routing::post(add::<S>))
        .route("/v1/networks/{network}/projects/{project}", delete(take_out::<S>))
        .route("/v1/networks/{network}/previews-reach-production", put(previews::<S>))
}

pub(crate) fn view(shown: &Shown) -> NetworkView {
    NetworkView {
        name: shown.network.name.to_string(),
        projects: shown.projects.iter().map(ToString::to_string).collect(),
        previews_reach_production: shown.network.previews_reach_production,
    }
}

async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<Vec<NetworkView>>, Failure> {
    Ok(Json(state.networks().list(&team).await?.iter().map(view).collect()))
}

async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(network): Path<String>,
) -> Result<Json<NetworkView>, Failure> {
    Ok(Json(view(&state.networks().show(&team, &network).await?)))
}

async fn create<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Result<Json<CreateNetwork>, JsonRejection>,
) -> Result<(StatusCode, Json<NetworkView>), Failure> {
    let Json(input) = body?;
    Ok((StatusCode::CREATED, Json(view(&state.networks().create(&team, &input.name).await?))))
}

async fn remove_network<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(network): Path<String>,
) -> Result<Response, Failure> {
    let deleted = state.networks().delete(&team, &network).await?;
    Ok(removal(deleted, NetworkDeleted { network, deleted }))
}

async fn add<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(network): Path<String>,
    body: Result<Json<AddToNetwork>, JsonRejection>,
) -> Result<Json<NetworkView>, Failure> {
    let Json(input) = body?;
    Ok(Json(view(&state.networks().add(&team, &network, &input.project).await?)))
}

async fn take_out<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((network, project)): Path<(String, String)>,
) -> Result<Json<NetworkView>, Failure> {
    Ok(Json(view(&state.networks().remove(&team, &network, &project).await?)))
}

async fn previews<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(network): Path<String>,
    body: Result<Json<PreviewsReachProduction>, JsonRejection>,
) -> Result<Json<NetworkView>, Failure> {
    let Json(input) = body?;
    let on = on_or_off(&input.state).ok_or_else(|| {
        Failure::new(ErrorCode::InvalidInput, format!("`{}` is not on or off", input.state.trim()))
    })?;
    Ok(Json(view(&state.networks().previews_reach_production(&team, &network, on).await?)))
}
