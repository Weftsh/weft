//! `tokens.create`, `tokens.list`, `tokens.revoke` (decision 0030): tokens for agents, made by people and
//! the operator. The guard in the contract keeps agent tokens out of all three.

use std::collections::BTreeSet;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::{Extension, Json};
use weft_application::NewAgentToken;
use weft_contracts::{CreateToken, ErrorCode, TokenCreated, TokenRevoked, TokenView};
use weft_domain::{ApiToken, Caller, ClientAccess, Project, ProjectId, Readable, TeamId};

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
    let tokens = state.accounts().tokens(&team).await?;
    // Read once, and only where a client was held to some of them.
    let some = tokens.iter().any(|token| chosen(token).is_some());
    let projects = if some { state.projects().list(&team).await? } else { Vec::new() };
    Ok(Json(tokens.iter().map(|token| view_among(token, &projects)).collect()))
}

/// The projects a client was held to, by id.
fn chosen(token: &ApiToken) -> Option<&BTreeSet<ProjectId>> {
    match token.client.as_ref().map(|client| &client.access)? {
        ClientAccess::Read(Readable::These(chosen)) => Some(chosen),
        ClientAccess::Read(Readable::Every) | ClientAccess::Full => None,
    }
}

/// One token as listed, with the names its projects have now.
pub(super) async fn view_with_names<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    token: &ApiToken,
) -> Result<TokenView, Failure> {
    let projects = if chosen(token).is_some() { state.projects().list(team).await? } else { Vec::new() };
    Ok(view_among(token, &projects))
}

fn view_among(token: &ApiToken, projects: &[Project]) -> TokenView {
    let names = |chosen: &BTreeSet<ProjectId>| {
        let there = projects.iter().filter(|project| chosen.contains(&project.id));
        there.map(|project| project.name.to_string()).collect()
    };
    TokenView { reads: chosen(token).map(names), ..view(token) }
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
        client: token.client.as_ref().map(|client| client.name.clone()),
        access: token.client.as_ref().map(|client| match client.access {
            ClientAccess::Full => "full".to_owned(),
            ClientAccess::Read(_) => "read".to_owned(),
        }),
        reads: None,
    }
}
