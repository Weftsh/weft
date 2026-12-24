//! Where a project's production is shown and checked: its verified custom domain when it has one, else its name on
//! the platform's domain (`weft_domain::canonical_domain`). Every view that names production's address, and the
//! uptime checks, ask here, so the dashboard, the CLI and MCP all say the same address. What only shows it takes the last
//! known verdict on a domain (`last_known_among`); what acts on it has the domain looked at (`verified_domain`).

use std::collections::BTreeMap;
use std::slice::from_ref;

use weft_application::{CanonicalProduction, Reached, UptimeError};
use weft_domain::{CustomDomain, DomainStatus, Project, ProjectId, Timestamp, canonical_domain};
use weft_ports::DomainStore as _;

use super::agent::unavailable;
use super::failure::Failure;
use crate::domain_verdicts::Against;
use crate::state::{AppState, Stores};

/// A public project's custom domains, and what they are checked against.
type Own = (ProjectId, Vec<CustomDomain>, Against);

/// `project`'s custom domains, if it may be shown at one. Where production is reached is read only if it has any.
async fn own_domains<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    now: Timestamp,
) -> Result<Vec<Own>, Failure> {
    let ids = from_ref(&project.id);
    if project.access.private {
        return Ok(Vec::new());
    }
    let domains = state.custom_domains.of_projects(ids).await.map_err(unavailable)?;
    if domains.is_empty() {
        return Ok(Vec::new());
    }
    let reached = state.domain_records().reached(&project.team, ids).await.map_err(unavailable)?;
    Ok(own_among(state, from_ref(project), &domains, &reached, now))
}

/// The custom domains of those of `projects` that have one and may be shown at it, by `domains`, theirs among them, and
/// where productions are `reached`. A private project has no public address (decision 0167), so it has none here.
fn own_among<S: Stores>(
    state: &AppState<S>,
    projects: &[Project],
    domains: &[(CustomDomain, ProjectId)],
    reached: &Reached,
    now: Timestamp,
) -> Vec<Own> {
    let records = state.domain_records();
    let of = |project: &Project| {
        let own = domains.iter().filter(|(_, of)| of == &project.id).map(|(domain, _)| domain.clone());
        let own: Vec<CustomDomain> = own.collect();
        let against = || (records.host(project), reached.production(&project.id, now));
        (!own.is_empty()).then(|| (project.id.clone(), own, against()))
    };
    projects.iter().filter(|project| !project.access.private).filter_map(of).collect()
}

/// For each of `projects`, all one team's, that has a custom domain last known verified, that domain: the shortest
/// verified one, then the first by name. For what shows projects: it waits for no look at a domain that was looked at
/// before, and only a moment for the others. `domains` are theirs, and productions are `reached` there. Where custom
/// domains are not checked, none can be known verified.
pub(super) async fn last_known_among<S: Stores>(
    state: &AppState<S>,
    projects: &[Project],
    domains: &[(CustomDomain, ProjectId)],
    reached: &Reached,
    now: Timestamp,
) -> BTreeMap<ProjectId, String> {
    last_known(state, projects, own_among(state, projects, domains, reached, now), now).await
}

async fn last_known<S: Stores>(
    state: &AppState<S>,
    projects: &[Project],
    own: Vec<Own>,
    now: Timestamp,
) -> BTreeMap<ProjectId, String> {
    let (Some(checks), Some(first)) = (&state.domain_checks, projects.first()) else {
        return BTreeMap::new();
    };
    let asked: Vec<_> =
        own.iter().flat_map(|(_, domains, against)| domains.iter().map(move |d| (d, against))).collect();
    let mut verdicts = checks.last_known(&first.team, &asked, now).await.into_iter();
    let mut found = BTreeMap::new();
    for (project, domains, _) in &own {
        let verified = |verdict: Option<DomainStatus>| verdict.is_some_and(|status| status.verified());
        let verdicts: Vec<_> = verdicts.by_ref().take(domains.len()).map(verified).collect();
        if let Some(domain) = canonical_domain(domains.iter().zip(verdicts)) {
            found.insert(project.clone(), domain.to_owned());
        }
    }
    found
}

/// The custom domain of one project last known verified, if it has one.
pub(crate) async fn last_known_domain<S: Stores>(
    state: &AppState<S>,
    project: &Project,
) -> Result<Option<String>, Failure> {
    if state.domain_checks.is_none() {
        return Ok(None);
    }
    let now = state.clock.now();
    let own = own_domains(state, project, now).await?;
    Ok(last_known(state, from_ref(project), own, now).await.remove(&project.id))
}

/// The verified custom domain of one project, if it has one, looked at now unless it was within the last seconds: for
/// what acts on the answer, a deploy or an uptime check.
pub(crate) async fn verified_domain<S: Stores>(
    state: &AppState<S>,
    project: &Project,
) -> Result<Option<String>, Failure> {
    let Some(checks) = &state.domain_checks else { return Ok(None) };
    let now = state.clock.now();
    let own = own_domains(state, project, now).await?;
    let Some((_, domains, (host, reached))) = own.first() else { return Ok(None) };
    let statuses = checks.statuses(&project.team, domains, host, reached, now, false).await;
    let verified = domains.iter().zip(statuses.iter().map(DomainStatus::verified));
    Ok(canonical_domain(verified).map(str::to_owned))
}

fn uptime_unread(failure: &Failure) -> UptimeError {
    UptimeError::Unavailable(failure.message().to_owned())
}

impl<S: Stores> CanonicalProduction for AppState<S> {
    async fn verified_domain(&self, project: &Project) -> Result<Option<String>, UptimeError> {
        verified_domain(self, project).await.map_err(|failure| uptime_unread(&failure))
    }
}

/// Production's address as it is shown: the custom domain last known verified.
#[derive(Debug)]
pub(crate) struct LastKnown<'a, S: Stores>(pub(crate) &'a AppState<S>);

impl<S: Stores> CanonicalProduction for LastKnown<'_, S> {
    async fn verified_domain(&self, project: &Project) -> Result<Option<String>, UptimeError> {
        last_known_domain(self.0, project).await.map_err(|failure| uptime_unread(&failure))
    }
}
