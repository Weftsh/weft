//! `tokens.create`, `tokens.list`, `tokens.revoke` (decision 0030): tokens for agents, made by people and
//! the operator. The guard in the contract keeps agent tokens out of all three.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::{Extension, Json};
use weft_application::NewAgentToken;
use weft_contracts::{CreateToken, ErrorCode, TokenCreated, TokenRevoked, TokenView};
use weft_domain::{ApiToken, Caller};

use super::Team;
use super::failure::Failure;
use crate::analytics::removal;
use crate::state::{AppState, Stores};

pub(super) async fn create<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    body: Result<Json<CreateToken>, JsonRejection>,
) -> Result<(StatusCode, Json<TokenCreated>), Failure> {
    let Json(input) = body?;
    let project = state.projects().get(&team, &input.project).await?;
    let days = input.days.as_deref().map(days).transpose()?;
    let new = NewAgentToken { name: input.name, project: project.name, reach: input.reach, days };
    let (token, kept) = state.accounts().make_agent_token(&team, &caller, new).await?;
    Ok((StatusCode::CREATED, Json(TokenCreated { token, view: view(&kept) })))
}

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<Vec<TokenView>>, Failure> {
    Ok(Json(state.accounts().tokens(&team).await?.iter().map(view).collect()))
}

pub(super) async fn revoke<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(id): Path<String>,
) -> Result<Response, Failure> {
    let revoked = state.accounts().revoke_token(&team, &id).await?;
    Ok(removal(revoked, TokenRevoked { id, revoked }))
}

fn days(text: &str) -> Result<u64, Failure> {
    text.trim()
        .parse()
        .map_err(|_| Failure::new(ErrorCode::InvalidInput, format!("`{text}` is not a number of days")))
}

/// A token as listed: never its digest, and never the token.
pub(super) fn view(token: &ApiToken) -> TokenView {
    let agent = token.agent.as_ref();
    TokenView {
        id: token.id.clone(),
        name: agent.map(|a| a.name.clone()),
        owner: token.login.as_ref().map(ToString::to_string),
        project: agent.map(|a| a.scope.project.to_string()),
        reach: agent.map(|a| a.scope.reach.to_string()),
        created_at: token.created_at.as_millis(),
        expires_at: Some(token.expires_at.as_millis()),
        client: token.client.clone(),
    }
}
