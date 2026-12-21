//! The DNS record each of a project's custom domains needs (decision 0064), worked out from where production runs
//! now, as the zone of Weft's own names is (decision 0050), and never stored.

use std::collections::BTreeSet;

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;

use weft_domain::{
    CustomDomain, DnsRecord, EnvTarget, Production, Project, Timestamp, points_by_address, production_host,
    records_for,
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
        let reached = self.production_reached_at(project, now).await?;
        Ok((
            production_host(&project.name, &weft_domain::project_scope(&project.id), self.platform_domain),
            reached,
        ))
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
        let host =
            production_host(&project.name, &weft_domain::project_scope(&project.id), self.platform_domain);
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

    /// The addresses production is reached at: its server's, once it is placed on one, or that of the server it is
    /// booked to move to, from the booking (decision 0071); live and placed nowhere, those of the team's online
    /// servers, as the zone points its name; otherwise none. While the team's edge mode is on, its edge address alone,
    /// wherever production runs or before it runs anywhere (decision 0086).
    async fn production_reached_at(
        &self,
        project: &Project,
        now: Timestamp,
    ) -> Result<BTreeSet<IpAddr>, DomainsError> {
        let unavailable = |e: &dyn std::fmt::Display| DomainsError::Unavailable(e.to_string());
        // The edge address never moves, so a domain may point at it before production runs anywhere.
        if let Some(edge) =
            self.servers.edge(&project.team).await.map_err(|e| unavailable(&e))?.filter(|e| e.on())
        {
            return Ok(BTreeSet::from([edge.address]));
        }
        let placements = self.servers.placements().await.map_err(|e| unavailable(&e))?;
        let placed =
            placements.iter().any(|p| p.project == project.id && p.environment == EnvTarget::Production);
        let live =
            self.deployments.alias(&project.id).await.map_err(|e| unavailable(&e))?.current().is_some();
        if !placed && !live {
            return Ok(BTreeSet::new());
        }
        let team = self.servers.list(&project.team).await.map_err(|e| unavailable(&e))?;
        let moving = self.servers.moving().await.map_err(|e| unavailable(&e))?;
        let booked = moving.iter().find(|m| {
            m.project == project.id && m.environment == EnvTarget::Production && m.phase.holds_room()
        });
        if let Some(to) = booked.and_then(|m| team.iter().find(|r| r.id == m.to)).and_then(|r| r.address) {
            return Ok(BTreeSet::from([to]));
        }
        Ok(addresses(&team, &placements, &project.id, EnvTarget::Production, now))
    }
}

#[cfg(test)]
#[path = "domain_records_tests.rs"]
mod tests;
