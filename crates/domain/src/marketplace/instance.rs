//! A provisioned marketplace service instance and its links into projects.

use std::collections::BTreeSet;
use std::fmt;

use crate::Timestamp;
use crate::env::EnvTarget;
use crate::ids::{ProjectId, ServerId, ServiceId, TeamId};
use crate::network::INTERNAL_SUFFIX;

use super::name::MarketplaceName;
use super::status::{ServiceEvent, ServiceStatus};
use super::template::{ServiceTemplate, TemplateId, UnknownWord};
use super::work::ServiceWork;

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
    Started { server: ServerId, port: u16 },
    Failed(String),
    Stopped,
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
    pub port: Option<u16>,
    pub links: BTreeSet<MarketplaceLink>,
    pub detail: Option<String>,
}

impl From<MarketplaceService> for ListedService {
    fn from(service: MarketplaceService) -> Self {
        let MarketplaceService { id, name, template, status, server, port, links, detail, .. } = service;
        Self { id, name, template, status, server, port, links, detail }
    }
}

impl MarketplaceService {
    /// Takes the change, or says where the service stands, which does not let it. One that holds memory runs on the server it
    /// holds it on, and starts on no other: nobody looked for room there.
    pub fn apply(&mut self, change: ServiceChange) -> Result<(), ServiceStatus> {
        let event = match change {
            ServiceChange::Started { .. } => ServiceEvent::Started,
            ServiceChange::Failed(_) => ServiceEvent::Failed,
            ServiceChange::Stopped => ServiceEvent::Stopped,
        };
        if let ServiceChange::Started { server, .. } = &change
            && self.memory_mb.is_some()
            && self.server.as_ref() != Some(server)
        {
            return Err(self.status);
        }
        self.status = self.status.after(event).ok_or(self.status)?;
        self.detail = None;
        match change {
            ServiceChange::Started { server, port } => {
                (self.server, self.port) = (Some(server), Some(port));
            }
            ServiceChange::Failed(why) => self.detail = Some(why),
            ServiceChange::Stopped => {}
        }
        Ok(())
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
