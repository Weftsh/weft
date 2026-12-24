//! Where a project's production is shown and checked: its verified custom domain when it has one, else its name on
//! the platform's domain (`weft_domain::canonical_domain`). Every view that names production's address, and the
//! uptime checks, ask here, so the dashboard, the CLI and MCP all say the same address.

use std::collections::BTreeMap;

use weft_application::UptimeError;
use weft_domain::{Project, ProjectId, canonical_domain};
use weft_ports::DomainStore as _;

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// For each of `projects` that is public and has a verified custom domain, that domain: the shortest verified one,
/// then the first by name. A private project has no public address (decision 0167), and where custom domains are not
/// checked none can be known verified, so neither is named here. All of `projects` are one team's, and where they are
/// reached is read once.
pub(crate) async fn verified_domains<S: Stores>(
    state: &AppState<S>,
    projects: &[Project],
) -> Result<BTreeMap<ProjectId, String>, Failure> {
    let Some(checks) = &state.domain_checks else { return Ok(BTreeMap::new()) };
    let public: Vec<&Project> = projects.iter().filter(|p| !p.access.private).collect();
    let Some(team) = public.first().map(|project| &project.team) else { return Ok(BTreeMap::new()) };
    let ids: Vec<ProjectId> = public.iter().map(|p| p.id.clone()).collect();
    let domains = state.custom_domains.of_projects(&ids).await.map_err(unavailable)?;
    let with_own: Vec<ProjectId> =
        ids.into_iter().filter(|id| domains.iter().any(|(_, of)| of == id)).collect();
    if with_own.is_empty() {
        return Ok(BTreeMap::new());
    }
    let now = state.clock.now();
    let records = state.domain_records();
    let reached = records.reached(team, &with_own).await.map_err(unavailable)?;
    let mut found = BTreeMap::new();
    for project in public {
        let own: Vec<_> =
            domains.iter().filter(|(_, of)| of == &project.id).map(|(domain, _)| domain.clone()).collect();
        if own.is_empty() {
            continue;
        }
        let (host, at) = (records.host(project), reached.production(&project.id, now));
        let statuses = checks.statuses(team, &own, &host, &at, now, false).await;
        let verified = own.iter().zip(&statuses).map(|(domain, status)| (domain, status.verified()));
        if let Some(domain) = canonical_domain(verified) {
            found.insert(project.id.clone(), domain.to_owned());
        }
    }
    Ok(found)
}

/// The verified custom domain of one project, if it has one.
pub(crate) async fn verified_domain<S: Stores>(
    state: &AppState<S>,
    project: &Project,
) -> Result<Option<String>, Failure> {
    Ok(verified_domains(state, std::slice::from_ref(project)).await?.remove(&project.id))
}

impl<S: Stores> weft_application::CanonicalProduction for AppState<S> {
    async fn verified_domain(&self, project: &Project) -> Result<Option<String>, UptimeError> {
        verified_domain(self, project)
            .await
            .map_err(|failure| UptimeError::Unavailable(failure.message().to_owned()))
    }
}
