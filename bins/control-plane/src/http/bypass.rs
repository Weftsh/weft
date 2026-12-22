//! `bypass.create`, `bypass.list`, `bypass.revoke`.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use weft_contracts::{BypassCreated, BypassList, BypassRevoked, BypassView, CreateBypass, ErrorCode};

use super::Team;
use super::failure::Failure;
use crate::analytics::removal;
use crate::state::{AppState, Stores};

pub(super) async fn create<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Bytes,
) -> Result<(StatusCode, Json<BypassCreated>), Failure> {
    let input: CreateBypass = if body.is_empty() {
        CreateBypass::default()
    } else {
        serde_json::from_slice(&body).map_err(|e| Failure::new(ErrorCode::InvalidInput, e.to_string()))?
    };
    let project = state.projects().get(&team, &name).await?;
    let (token, kept) = state.bypass().create(&project.id, input.scope.as_deref().unwrap_or("")).await?;
    Ok((
        StatusCode::CREATED,
        Json(BypassCreated { id: kept.id, token, scope: kept.scope.as_str().to_owned() }),
    ))
}

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<BypassList>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let tokens = state.bypass().list(&project.id).await?;
    let tokens = tokens
        .into_iter()
        .map(|t| BypassView {
            id: t.id,
            scope: t.scope.as_str().to_owned(),
            created_at: t.created_at.as_millis(),
        })
        .collect();
    Ok(Json(BypassList { tokens }))
}

pub(super) async fn revoke<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((name, id)): Path<(String, String)>,
) -> Result<Response, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let revoked = state.bypass().revoke(&project.id, &id).await?;
    Ok(removal(revoked, BypassRevoked { id, revoked }))
}
