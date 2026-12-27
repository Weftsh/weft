//! Where a project's production is shown and checked: its verified custom domain when it has one, else its name on
//! the platform's domain (`weft_domain::canonical_domain`). Every view that names production's address, and the
//! uptime checks, ask here, so the dashboard, the CLI and MCP all say the same address. What only shows it takes the last
//! known verdict on a domain (`last_known_among`); what acts on it has the domain looked at (`verified_domain`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::slice::from_ref;

use weft_application::{CanonicalProduction, Reached, UptimeError};
use weft_domain::{CustomDomain, DomainStatus, Project, ProjectId, TeamId, Timestamp, canonical_domain};
use weft_ports::{DomainStore as _, EdgeStore as _, MoveStore as _, ServerStore as _};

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

/// The verified custom domain of one project, if it has one, looked at now unless it was within the last seconds: for
/// what acts on the answer, a deploy or an uptime check.
pub(crate) async fn verified_domain<S: Stores>(
    state: &AppState<S>,
    project: &Project,
) -> Result<Option<String>, Failure> {
    if state.domain_checks.is_none() {
        return Ok(None);
    }
    let now = state.clock.now();
    let own = own_domains(state, project, now).await?;
    Ok(looked_at(state, project, &own, now).await)
}

/// `verified_domain` by what was read already: `domains`, the project's among them, and where productions were `reached` at
/// `read_at`. A domain is looked at in DNS all the same.
pub(super) async fn verified_among<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    domains: &[(CustomDomain, ProjectId)],
    reached: &Reached,
    read_at: Timestamp,
) -> Option<String> {
    let own = own_among(state, from_ref(project), domains, reached, read_at);
    looked_at(state, project, &own, state.clock.now()).await
}

/// The verified one of `own`, `project`'s domains, if any is, looked at now unless it was within the last seconds.
async fn looked_at<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    own: &[Own],
    now: Timestamp,
) -> Option<String> {
    let (Some(checks), Some((_, domains, (host, reached)))) = (&state.domain_checks, own.first()) else {
        return None;
    };
    let statuses = checks.statuses(&project.team, domains, host, reached, now, false).await;
    let verified = domains.iter().zip(statuses.iter().map(DomainStatus::verified));
    canonical_domain(verified).map(str::to_owned)
}

/// What the database says of where productions are served, read once for those of every team: the domains of each project
/// that has any, and where the productions of each such project's team are reached. A domain is still looked at in DNS
/// when it is asked for.
#[derive(Debug)]
pub(crate) struct ReadAhead<S: Stores> {
    state: AppState<S>,
    /// When all this was read. Which servers are online is judged as of then: by the time of a late check, one that
    /// is well would look offline, only because nobody read again that it was heard from.
    read_at: Timestamp,
    domains: HashMap<ProjectId, Vec<(CustomDomain, ProjectId)>>,
    reached: HashMap<TeamId, Reached>,
}

impl<S: Stores> AppState<S> {
    /// Where each of `live` is served, projects of any team that all have something in production. Where they are
    /// reached is read only if one has a domain.
    pub(crate) async fn read_ahead(&self, live: &[Project]) -> Result<ReadAhead<S>, UptimeError> {
        let read_at = self.clock.now();
        let mut ahead =
            ReadAhead { state: self.clone(), read_at, domains: HashMap::new(), reached: HashMap::new() };
        if self.domain_checks.is_none() {
            return Ok(ahead);
        }
        let ids: Vec<ProjectId> = live.iter().map(|project| project.id.clone()).collect();
        for (domain, project) in self.custom_domains.of_projects(&ids).await? {
            ahead.domains.entry(project.clone()).or_default().push((domain, project));
        }
        if ahead.domains.is_empty() {
            return Ok(ahead);
        }
        let ids: Vec<ProjectId> = ahead.domains.keys().cloned().collect();
        let edges = self.servers.edges().await?;
        let placements = self.servers.placements_of(&ids).await?;
        // ast-grep-ignore: every-teams-rows-for-one -- the uptime pass's, once for the projects of every team.
        let moving = self.servers.moving().await?;
        // Whenever a server was last heard from: an app placed on a quiet one is still reached there.
        // ast-grep-ignore: fleet-read-for-a-call -- the uptime pass's, once a minute for every team: no call asks for it.
        let fleet = self.servers.fleet(Timestamp::from_millis(0)).await?;
        let mut teams: BTreeMap<&TeamId, BTreeSet<ProjectId>> = BTreeMap::new();
        for project in live.iter().filter(|project| ahead.domains.contains_key(&project.id)) {
            teams.entry(&project.team).or_default().insert(project.id.clone());
        }
        // Each team by its own rows alone.
        for (team, live) in teams {
            let edge = edges.iter().find(|edge| &edge.team == team);
            let placements = placements.iter().filter(|p| live.contains(&p.project)).cloned().collect();
            let servers = fleet.iter().filter(|server| &server.team == team).cloned().collect();
            let moving = moving.iter().filter(|moving| &moving.team == team).cloned().collect();
            ahead.reached.insert(team.clone(), Reached::among(edge, placements, live, servers, moving));
        }
        Ok(ahead)
    }
}

impl<S: Stores> CanonicalProduction for ReadAhead<S> {
    async fn verified_domain(&self, project: &Project) -> Result<Option<String>, UptimeError> {
        let of = (self.domains.get(&project.id), self.reached.get(&project.team));
        let (Some(domains), Some(reached)) = of else { return Ok(None) };
        Ok(verified_among(&self.state, project, domains, reached, self.read_at).await)
    }
}

fn uptime_unread(failure: &Failure) -> UptimeError {
    UptimeError::Unavailable(failure.message().to_owned())
}

impl<S: Stores> CanonicalProduction for AppState<S> {
    async fn verified_domain(&self, project: &Project) -> Result<Option<String>, UptimeError> {
        verified_domain(self, project).await.map_err(|failure| uptime_unread(&failure))
    }
}

/// Production's address as it is shown: the custom domain last known verified, once it was looked up (`last_known_among`).
#[derive(Debug)]
pub(super) struct Known(pub(super) Option<String>);

impl CanonicalProduction for Known {
    async fn verified_domain(&self, _: &Project) -> Result<Option<String>, UptimeError> {
        Ok(self.0.clone())
    }
}
