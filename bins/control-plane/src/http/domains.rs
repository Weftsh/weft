//! `domains.add`, `domains.list`, `domains.remove`.

#[path = "domains_tls.rs"]
mod domains_tls;

use std::collections::BTreeSet;
use std::net::IpAddr;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use weft_adapter_postgres::ProjectList;
use weft_contracts::{
    AddDomain, DomainList, DomainRecord, DomainRemoved, DomainTarget, DomainView, ErrorCode,
};
use weft_domain::{CustomDomain, DnsRecord, DomainStatus, Project, ServerApps};
use weft_ports::AppStateStore as _;

use super::agent::unavailable;
use super::failure::Failure;
use super::{Team, app_states, project_list};
use crate::analytics::removal;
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
    DomainView {
        url: format!("https://{domain}"),
        domain: domain.to_string(),
        records,
        status: None,
        status_detail: None,
    }
}

/// What a team's servers said of their apps, and the addresses a project's production is reached at: what its domains are
/// shown by, and the team's list of projects where it was read.
struct By<'r> {
    reached: BTreeSet<IpAddr>,
    words: Vec<ServerApps>,
    listed: Option<&'r ProjectList>,
}

/// `domains`, `project`'s own, as `shown` once what they are shown by is read.
pub(super) async fn with_records<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    domains: Vec<CustomDomain>,
    fresh: bool,
) -> Result<Vec<DomainView>, Failure> {
    if domains.is_empty() {
        return Ok(Vec::new());
    }
    let (_, reached) = state.domain_records().production(project, state.clock.now()).await?;
    let words = app_states::fresh(state, &project.team).await?;
    shown(state, project, domains, By { reached, words, listed: None }, fresh).await
}

/// Each domain with the record it needs to reach `project`'s production, as things stand now (decision 0064), and
/// where it stands as a visitor finds it (decision 0098), with its own servers' word on why its certificate is
/// missing (decision 0210): checked afresh when `fresh`, or else as checked within
/// the last few seconds.
async fn shown<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    domains: Vec<CustomDomain>,
    By { reached, words, listed }: By<'_>,
    fresh: bool,
) -> Result<Vec<DomainView>, Failure> {
    let now = state.clock.now();
    let records = state.domain_records();
    let statuses = match &state.domain_checks {
        Some(checks) if !domains.is_empty() => {
            let host = records.host(project);
            checks
                .statuses(&project.team, &domains, &host, &reached, now, fresh)
                .await
                .into_iter()
                .map(Some)
                .collect()
        }
        _ => vec![None; domains.len()],
    };
    let troubles = domains_tls::troubles(state, project, &domains, words, listed).await?;
    let found = records.given(project, domains, &reached);
    let shown = |(found, status): ((CustomDomain, Vec<DnsRecord>), Option<DomainStatus>)| {
        let trouble = troubles.get(found.0.as_str()).map(String::as_str);
        with_status(view(found), status, trouble)
    };
    Ok(found.into_iter().zip(statuses).map(shown).collect())
}

/// `view` with where the domain stands, and `trouble`, what its servers say keeps its certificate away; that alone
/// where the control plane checks no domains.
fn with_status(view: DomainView, status: Option<DomainStatus>, trouble: Option<&str>) -> DomainView {
    let Some(status) = status.map(|status| status.explained_by(trouble)) else {
        return DomainView { status_detail: trouble.map(str::to_owned), ..view };
    };
    DomainView {
        status: Some(status.word().to_owned()),
        status_detail: status.detail().map(str::to_owned),
        ..view
    }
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
    let mut added = with_records(&state, &project, vec![domain], true).await?;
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
    let now = state.clock.now();
    // Asked at once: neither waits for the other.
    let (read, words) = tokio::join!(
        S::project_list(&state, &team, now),
        state.app_states.read(&team, app_states::since(now))
    );
    let read = read.map_err(unavailable)?;
    let project = project_list::named(&state, &team, &read, &name).await?;
    let words = app_states::fresh_among(words?, &read.servers, now);
    let reached = project_list::reached(&read).production(&project.id, now);
    let records = state.domain_records();
    let (host, published) = (records.host(project), records.published);
    let addresses: Vec<String> = reached.iter().map(ToString::to_string).collect();
    let own = S::domains_of(&state, &read, &project.id).await.map_err(unavailable)?;
    let by = By { reached, words, listed: Some(&read) };
    let domains = shown(&state, project, own, by, false).await?;
    // Nothing to point at: no name Weft publishes, and no address.
    let target = (published || !addresses.is_empty()).then_some(DomainTarget { host, published, addresses });
    Ok(Json(DomainList { domains, target }))
}

pub(super) async fn remove<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((name, domain)): Path<(String, String)>,
) -> Result<Response, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let removed = state.custom_domains().remove(&project, &domain).await?;
    let domain = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if let Some(checks) = state.domain_checks.as_ref().filter(|_| removed) {
        checks.forget(std::slice::from_ref(&domain));
    }
    Ok(removal(removed, DomainRemoved { domain, removed }))
}
