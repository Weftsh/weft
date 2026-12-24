//! Where a project's production is shown and checked: its verified custom domain when it has one, else its name on
//! the platform's domain (`weft_domain::canonical_domain`). Every view that names production's address, and the
//! uptime checks, ask here, so the dashboard, the CLI and MCP all say the same address. What only shows it takes the last
//! known verdict on a domain (`last_known_domains`); what acts on it has the domain looked at (`verified_domain`).

use std::collections::BTreeMap;

use weft_application::{CanonicalProduction, UptimeError};
use weft_domain::{CustomDomain, DomainStatus, Project, ProjectId, Timestamp, canonical_domain};
use weft_ports::DomainStore as _;

use super::agent::unavailable;
use super::failure::Failure;
use crate::domain_verdicts::Against;
use crate::state::{AppState, Stores};

/// A public project's custom domains, and what they are checked against.
type Own = (ProjectId, Vec<CustomDomain>, Against);

/// The custom domains of those of `projects` that may be shown at one, with the team they all are of, and the time. A
/// private project has no public address (decision 0167), and where custom domains are not checked none can be known
/// verified, so neither is named here. Where they are reached is read once.
async fn own_domains<S: Stores>(
    state: &AppState<S>,
    projects: &[Project],
    now: Timestamp,
) -> Result<Vec<Own>, Failure> {
    let public: Vec<&Project> = projects.iter().filter(|p| !p.access.private).collect();
    let Some(team) = public.first().map(|project| &project.team) else { return Ok(Vec::new()) };
    let ids: Vec<ProjectId> = public.iter().map(|p| p.id.clone()).collect();
    let domains = state.custom_domains.of_projects(&ids).await.map_err(unavailable)?;
    let with_own: Vec<ProjectId> =
        ids.into_iter().filter(|id| domains.iter().any(|(_, of)| of == id)).collect();
    if with_own.is_empty() {
        return Ok(Vec::new());
    }
    let records = state.domain_records();
    let reached = records.reached(team, &with_own).await.map_err(unavailable)?;
    let of = |project: &&Project| {
        let own = domains.iter().filter(|(_, of)| of == &project.id).map(|(domain, _)| domain.clone());
        (project.id.clone(), own.collect(), (records.host(project), reached.production(&project.id, now)))
    };
    Ok(public.iter().filter(|project| with_own.contains(&project.id)).map(of).collect())
}

/// For each of `projects`, all one team's, that has a custom domain last known verified, that domain: the shortest
/// verified one, then the first by name. For what shows projects: it waits for no look at a domain that was looked at
/// before, and only a moment for the others.
pub(crate) async fn last_known_domains<S: Stores>(
    state: &AppState<S>,
    projects: &[Project],
) -> Result<BTreeMap<ProjectId, String>, Failure> {
    let (Some(checks), Some(first)) = (&state.domain_checks, projects.first()) else {
        return Ok(BTreeMap::new());
    };
    let now = state.clock.now();
    let own = own_domains(state, projects, now).await?;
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
    Ok(found)
}

/// The custom domain of one project last known verified, if it has one.
pub(crate) async fn last_known_domain<S: Stores>(
    state: &AppState<S>,
    project: &Project,
) -> Result<Option<String>, Failure> {
    Ok(last_known_domains(state, std::slice::from_ref(project)).await?.remove(&project.id))
}

/// The verified custom domain of one project, if it has one, looked at now unless it was within the last seconds: for
/// what acts on the answer, a deploy or an uptime check.
pub(crate) async fn verified_domain<S: Stores>(
    state: &AppState<S>,
    project: &Project,
) -> Result<Option<String>, Failure> {
    let Some(checks) = &state.domain_checks else { return Ok(None) };
    let now = state.clock.now();
    let own = own_domains(state, std::slice::from_ref(project), now).await?;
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
