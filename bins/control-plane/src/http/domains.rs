//! `domains.add`, `domains.list`, `domains.remove`.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use weft_contracts::{AddDomain, DomainList, DomainRemoved, DomainView};
use weft_domain::CustomDomain;

use super::Team;
use super::failure::Failure;
use crate::state::{AppState, Stores};

fn view(domain: &CustomDomain) -> DomainView {
    DomainView { domain: domain.to_string(), url: format!("https://{domain}") }
}

pub(super) async fn add<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<AddDomain>, JsonRejection>,
) -> Result<(StatusCode, Json<DomainView>), Failure> {
    let Json(input) = body?;
    let project = state.projects().get(&team, &name).await?;
    let domain = state.custom_domains().add(&project, &input.domain).await?;
    Ok((StatusCode::CREATED, Json(view(&domain))))
}

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<DomainList>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let domains = state.custom_domains().list(&project).await?;
    Ok(Json(DomainList { domains: domains.iter().map(view).collect() }))
}

pub(super) async fn remove<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((name, domain)): Path<(String, String)>,
) -> Result<Json<DomainRemoved>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let removed = state.custom_domains().remove(&project, &domain).await?;
    Ok(Json(DomainRemoved { domain: domain.trim().trim_end_matches('.').to_ascii_lowercase(), removed }))
}
