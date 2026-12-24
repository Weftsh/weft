//! The DNS record each of a project's custom domains needs (decision 0064), worked out from where production runs
//! now, as the zone of Weft's own names is (decision 0050), and never stored.

use std::collections::BTreeSet;
use std::slice::from_ref;

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;

use weft_domain::{
    CustomDomain, DnsRecord, EdgeRecord, EnvTarget, Move, Placement, Production, Project, ProjectId,
    ServerRecord, TeamId, Timestamp, points_by_address, production_host, records_for,
};
use weft_ports::{DeploymentStore, EdgeStore, MoveStore, ServerStore};

use crate::domains::DomainsError;
use crate::names::addresses;

/// What the records depend on: where production runs, its own name, and whether Weft publishes that name.
#[derive(Debug)]
pub struct DomainRecords<'a, D, S> {
    pub deployments: &'a D,
    pub servers: &'a S,
    pub platform_domain: &'a str,
    /// Whether this control plane publishes Weft's names in DNS (its own name server, Cloudflare or Route 53).
    pub published: bool,
}

impl<D: DeploymentStore, S: ServerStore + MoveStore + EdgeStore> DomainRecords<'_, D, S> {
    /// Each of `domains` with the records it needs to reach `project`'s production.
    pub async fn of(
        &self,
        project: &Project,
        domains: Vec<CustomDomain>,
        now: Timestamp,
    ) -> Result<Vec<(CustomDomain, Vec<DnsRecord>)>, DomainsError> {
        let (host, reached) = self.production(project, now).await?;
        let production = Production { host: &host, published: self.published, addresses: &reached };
        Ok(domains
            .into_iter()
            .map(|domain| {
                let records = records_for(&domain, production);
                (domain, records)
            })
            .collect())
    }

    /// Production's own name and the addresses it is reached at now: what a custom domain points at, by name or by
    /// address, and what checking it from outside asks about (decision 0098).
    pub async fn production(
        &self,
        project: &Project,
        now: Timestamp,
    ) -> Result<(String, BTreeSet<IpAddr>), DomainsError> {
        let reached = self.reached(&project.team, from_ref(&project.id)).await?.production(&project.id, now);
        Ok((self.host(project), reached))
    }

    /// Production's own name.
    pub fn host(&self, project: &Project) -> String {
        production_host(&project.name, &weft_domain::project_scope(&project.id), self.platform_domain)
    }

    /// Production's own name, whether Weft publishes it, and the addresses production is reached at: where a custom
    /// domain points, known before any domain is added, so its DNS can be made up front.
    pub async fn target(
        &self,
        project: &Project,
        now: Timestamp,
    ) -> Result<(String, bool, BTreeSet<IpAddr>), DomainsError> {
        let (host, reached) = self.production(project, now).await?;
        Ok((host, self.published, reached))
    }

    /// Those of `domains` that reach `project`'s production by a server's address, each with the records it needs
    /// once production runs at `to`: what a person changes by hand at the domain's DNS provider as production moves
    /// there (decision 0071). Each has none while `to` has no address.
    pub fn to_repoint(
        &self,
        project: &Project,
        domains: Vec<CustomDomain>,
        to: Option<IpAddr>,
    ) -> Vec<(CustomDomain, Vec<DnsRecord>)> {
        let host = self.host(project);
        let reached: BTreeSet<IpAddr> = to.into_iter().collect();
        let production = Production { host: &host, published: self.published, addresses: &reached };
        domains
            .into_iter()
            .filter(|domain| points_by_address(domain, self.published))
            .map(|domain| {
                let records = records_for(&domain, production);
                (domain, records)
            })
            .collect()
    }

    /// Where the productions of `projects`, each one of `team`'s, are reached now, read once for all of them.
    pub async fn reached(&self, team: &TeamId, projects: &[ProjectId]) -> Result<Reached, DomainsError> {
        let unavailable = |e: &dyn std::fmt::Display| DomainsError::Unavailable(e.to_string());
        let edge = self.servers.edge(team).await.map_err(|e| unavailable(&e))?;
        if let Some(edge) = edge.filter(|e| e.on()) {
            return Ok(Reached { edge: Some(edge.address), ..Reached::default() });
        }
        let placements = self.servers.placements_of(projects).await.map_err(|e| unavailable(&e))?;
        // Whether a production is live matters only where it is placed nowhere.
        let nowhere: Vec<ProjectId> =
            projects.iter().filter(|project| !is_placed(&placements, project)).cloned().collect();
        let mut live = BTreeSet::new();
        if !nowhere.is_empty() {
            let stands = self.deployments.standing(&nowhere).await.map_err(|e| unavailable(&e))?;
            let serving = nowhere.iter().zip(stands).filter(|(_, stands)| stands.production.is_some());
            live.extend(serving.map(|(project, _)| project.clone()));
            if nowhere.len() == projects.len() && live.is_empty() {
                return Ok(Reached::default());
            }
        }
        let servers = self.servers.list(team).await.map_err(|e| unavailable(&e))?;
        let moving = self.servers.moving_in(team).await.map_err(|e| unavailable(&e))?;
        Ok(Reached { edge: None, placements, live, servers, moving })
    }
}

fn is_placed(placements: &[Placement], project: &ProjectId) -> bool {
    placements.iter().any(|p| &p.project == project && p.environment == EnvTarget::Production)
}

/// What the addresses a team's productions are reached at are worked out from.
#[derive(Debug, Default)]
pub struct Reached {
    /// The team's edge address, while its edge mode is on.
    edge: Option<IpAddr>,
    placements: Vec<Placement>,
    /// Those of the projects that are live: it matters for those placed nowhere.
    live: BTreeSet<ProjectId>,
    servers: Vec<ServerRecord>,
    moving: Vec<Move>,
}

impl Reached {
    /// By all of a team's servers, placements and moves in flight, its `edge`, and those of its projects that are `live`.
    pub fn among(
        edge: Option<&EdgeRecord>,
        placements: Vec<Placement>,
        live: BTreeSet<ProjectId>,
        servers: Vec<ServerRecord>,
        moving: Vec<Move>,
    ) -> Self {
        let edge = edge.filter(|edge| edge.on()).map(|edge| edge.address);
        Self { edge, placements, live, servers, moving }
    }

    /// The addresses `project`'s production is reached at: its server's, once it is placed on one, or that of the server
    /// it is booked to move to, from the booking (decision 0071); live and placed nowhere, those of the team's online
    /// servers, as the zone points its name; otherwise none. While the team's edge mode is on, its edge address alone,
    /// wherever production runs or before it runs anywhere (decision 0086): that never moves, so a domain may point at it
    /// before then.
    pub fn production(&self, project: &ProjectId, now: Timestamp) -> BTreeSet<IpAddr> {
        if let Some(edge) = self.edge {
            return BTreeSet::from([edge]);
        }
        if !is_placed(&self.placements, project) && !self.live.contains(project) {
            return BTreeSet::new();
        }
        let booked = self.moving.iter().find(|m| {
            &m.project == project && m.environment == EnvTarget::Production && m.phase.holds_room()
        });
        let to = booked.and_then(|m| self.servers.iter().find(|r| r.id == m.to)).and_then(|r| r.address);
        to.map_or_else(
            || addresses(&self.servers, &self.placements, project, EnvTarget::Production, now),
            |to| BTreeSet::from([to]),
        )
    }
}

#[cfg(test)]
#[path = "domain_records_tests.rs"]
mod tests;
