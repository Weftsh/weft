//! A provisioned marketplace service instance and its links into projects.

use std::collections::BTreeSet;
use std::fmt;

use crate::Timestamp;
use crate::env::EnvTarget;
use crate::ids::{ProjectId, ServerId, ServiceId, TeamId};
use crate::names::service_scope;
use crate::network::INTERNAL_SUFFIX;

use super::catalog::catalog_entry;
use super::name::MarketplaceName;
use super::status::{ServiceEvent, ServiceStatus};
use super::template::{ServiceTemplate, TemplateId, UnknownWord};
use super::work::ServiceWork;

/// The service `by`, which a project reaches on `port` in `target`: an app reaches one service on a port (decision 2051).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortTaken {
    pub port: u16,
    pub target: EnvTarget,
    pub by: MarketplaceName,
}

/// An environment variable value ready to inject into a linked project.
#[derive(Clone, PartialEq, Eq)]
pub struct ExportedEnv {
    pub name: String,
    pub value: String,
}

impl fmt::Debug for ExportedEnv {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExportedEnv").field("name", &self.name).finish_non_exhaustive()
    }
}

/// One environment of a project linked to a service: it holds the variables the template exports.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MarketplaceLink {
    pub project: ProjectId,
    pub target: EnvTarget,
}

/// What its server says of a service, applied under the store's lock where `TRANSITIONS` lets it. Its links change with the
/// variables they write, and its backups and restores with their records, each in one step of the store's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceChange {
    /// How far a start is, or what holds it up. The status stays.
    Progress(String),
    /// It listens at this port of the server's loopback.
    Started { port: u16 },
    /// Why it is not started again.
    Failed(String),
    /// Why it does not run now.
    Stopped(String),
}

/// A team's provisioned marketplace service.
#[derive(Clone, PartialEq, Eq)]
pub struct MarketplaceService {
    pub id: ServiceId,
    pub team: TeamId,
    pub name: MarketplaceName,
    pub template: TemplateId,
    pub status: ServiceStatus,
    /// Server the agent runs it on, once placed.
    pub server: Option<ServerId>,
    /// The image it was made with, which it keeps; `None` where none was written down.
    pub image: Option<String>,
    /// The megabytes it holds on its server, taken there as an app's are; `None` where it holds none.
    pub memory_mb: Option<u64>,
    /// Host port forwarded to the container.
    pub port: Option<u16>,
    /// The backup or restore its server is running, if any.
    pub work: Option<ServiceWork>,
    /// Database/role password (or equivalent), sealed; never logged.
    pub sealed_password: Vec<u8>,
    pub links: BTreeSet<MarketplaceLink>,
    pub created_at: Timestamp,
    pub detail: Option<String>,
}

impl fmt::Debug for MarketplaceService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MarketplaceService")
            .field("id", &self.id)
            .field("team", &self.team)
            .field("name", &self.name)
            .field("template", &self.template)
            .field("status", &self.status)
            .field("server", &self.server)
            .field("image", &self.image)
            .field("memory_mb", &self.memory_mb)
            .field("port", &self.port)
            .field("work", &self.work)
            .field("links", &self.links)
            .field("created_at", &self.created_at)
            .field("detail", &self.detail)
            .finish_non_exhaustive()
    }
}

/// A service as its team is shown it: all but its password, for which there is no place here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedService {
    pub id: ServiceId,
    pub name: MarketplaceName,
    pub template: TemplateId,
    pub status: ServiceStatus,
    pub server: Option<ServerId>,
    pub image: Option<String>,
    pub port: Option<u16>,
    pub links: BTreeSet<MarketplaceLink>,
    pub detail: Option<String>,
}

impl From<MarketplaceService> for ListedService {
    fn from(service: MarketplaceService) -> Self {
        let MarketplaceService { id, name, template, status, server, image, port, links, detail, .. } =
            service;
        Self { id, name, template, status, server, image, port, links, detail }
    }
}

/// Where people reach a service whose template has a door: `<service>-<scope>.<platform domain>`, its scope made from
/// its id as a project's is from its own (decision 0195).
pub fn service_host(name: &MarketplaceName, id: &ServiceId, platform_domain: &str) -> String {
    format!("{name}-{}.{platform_domain}", service_scope(id))
}

impl MarketplaceService {
    /// Whether `server` has a say over the service: it is on that one, or on none yet.
    pub fn hears(&self, server: &ServerId) -> bool {
        self.server.as_ref().is_none_or(|on| on == server)
    }

    /// Takes what `server` says, or says where the service stands, which does not let it. One that holds memory runs on the
    /// server it holds it on, and starts on no other: nobody looked for room there. How far a start is counts only while one
    /// may be under way, so a late word does not take the place of why the service failed.
    pub fn apply(&mut self, server: &ServerId, change: ServiceChange) -> Result<(), ServiceStatus> {
        let starts = matches!(change, ServiceChange::Started { .. });
        if !self.hears(server) || (starts && self.memory_mb.is_some() && self.server.is_none()) {
            return Err(self.status);
        }
        let to = match change {
            ServiceChange::Progress(_) => {
                matches!(self.status, ServiceStatus::Provisioning | ServiceStatus::Stopped)
                    .then_some(self.status)
            }
            ServiceChange::Started { .. } => self.status.after(ServiceEvent::Started),
            ServiceChange::Failed(_) => self.status.after(ServiceEvent::Failed),
            ServiceChange::Stopped(_) => self.status.after(ServiceEvent::Stopped),
        };
        self.status = to.ok_or(self.status)?;
        self.detail = match change {
            ServiceChange::Started { port } => {
                (self.server, self.port) = (Some(server.clone()), Some(port));
                None
            }
            ServiceChange::Progress(said) | ServiceChange::Failed(said) | ServiceChange::Stopped(said) => {
                Some(said)
            }
        };
        Ok(())
    }

    /// The port a linked app reaches it on, which alone decides what answers there (decision 2051): its template's, not
    /// `port`, which is its server's. `None` for one whose template runs nothing.
    pub fn port_in_app(&self) -> Option<u16> {
        catalog_entry(&self.template)?.runtime.as_ref().map(|runtime| runtime.port)
    }

    /// What keeps this service from being linked to `project` in `targets`: the first of `services` that the project reaches
    /// on the same port in one of them. The service itself never is.
    pub fn port_taken<'a>(
        &self,
        project: &ProjectId,
        targets: &BTreeSet<EnvTarget>,
        services: impl IntoIterator<Item = &'a Self>,
    ) -> Option<PortTaken> {
        let port = self.port_in_app()?;
        services.into_iter().find_map(|other| {
            let on_it = other.id != self.id && other.port_in_app() == Some(port);
            let mut links = other.links.iter().filter(|_| on_it);
            let link = links.find(|link| link.project == *project && targets.contains(&link.target))?;
            Some(PortTaken { port, target: link.target, by: other.name.clone() })
        })
    }

    /// The name a linked app finds the service by, whichever server it runs on. Never an address: a server's loopback is out
    /// of an app's reach, and one written into a variable would be wrong once the service moves. Two labels before
    /// `.internal`, so it is no project's (decision 0167). What answers to it is what the runtime owes (decision 0214).
    pub fn host(&self) -> String {
        format!("{}.services{INTERNAL_SUFFIX}", self.name)
    }

    /// The variables a link to this service writes, as its `template` has them.
    pub fn exported(
        &self,
        template: &ServiceTemplate,
        password: &str,
    ) -> Result<Vec<ExportedEnv>, UnknownWord> {
        template.exported(&self.host(), password).collect()
    }
}
