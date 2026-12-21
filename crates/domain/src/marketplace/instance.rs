//! A provisioned marketplace service instance and its links into projects.

use std::collections::BTreeSet;
use std::fmt;

use crate::Timestamp;
use crate::env::EnvTarget;
use crate::ids::{ProjectId, ServerId, ServiceId, TeamId};

use super::name::MarketplaceName;
use super::status::{ServiceEvent, ServiceStatus};
use super::template::TemplateId;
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
            .field("port", &self.port)
            .field("work", &self.work)
            .field("links", &self.links)
            .field("created_at", &self.created_at)
            .field("detail", &self.detail)
            .finish_non_exhaustive()
    }
}

impl MarketplaceService {
    /// Takes the change, or says where the service stands, which does not let it.
    pub fn apply(&mut self, change: ServiceChange) -> Result<(), ServiceStatus> {
        let event = match change {
            ServiceChange::Started { .. } => ServiceEvent::Started,
            ServiceChange::Failed(_) => ServiceEvent::Failed,
            ServiceChange::Stopped => ServiceEvent::Stopped,
        };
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

    /// Connection string for Self-Hosted Neon / Postgres-shaped templates.
    pub fn postgres_url(user: &str, password: &str, host: &str, port: u16, database: &str) -> String {
        format!("postgres://{user}:{password}@{host}:{port}/{database}")
    }
}
