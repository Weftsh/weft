//! `domains.add`, `domains.list`, `domains.remove`.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use weft_contracts::{AddDomain, DomainList, DomainRecord, DomainRemoved, DomainView, ErrorCode};
use weft_domain::{CustomDomain, DnsRecord, Project};

use super::Team;
use super::failure::Failure;
use crate::state::{AppState, Stores};

pub(super) fn view((domain, records): (CustomDomain, Vec<DnsRecord>)) -> DomainView {
    let records = records
        .into_iter()
        .map(|r| DomainRecord {
            kind: r.kind.as_str().to_owned(),
            name: r.name,
            zone: r.zone,
            value: r.value,
        })
        .collect();
    DomainView { url: format!("https://{domain}"), domain: domain.to_string(), records }
}

/// Each domain with the record it needs to reach `project`'s production, as things stand now (decision 0064).
async fn with_records<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    domains: Vec<CustomDomain>,
) -> Result<Vec<DomainView>, Failure> {
    let found = state.domain_records().of(project, domains, state.clock.now()).await?;
    Ok(found.into_iter().map(view).collect())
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
    let mut added = with_records(&state, &project, vec![domain]).await?;
    // One domain in, one view out.
    let added = added
        .pop()
        .ok_or_else(|| Failure::new(ErrorCode::Unavailable, "the domain was added, but not read back"))?;
    Ok((StatusCode::CREATED, Json(added)))
}

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<DomainList>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let domains = state.custom_domains().list(&project).await?;
    Ok(Json(DomainList { domains: with_records(&state, &project, domains).await? }))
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
