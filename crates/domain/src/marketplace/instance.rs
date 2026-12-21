//! A provisioned marketplace service instance and its links into projects.

use std::collections::BTreeSet;
use std::fmt;

use crate::Timestamp;
use crate::env::EnvTarget;
use crate::ids::{ProjectId, ServerId, ServiceId, TeamId};

use super::name::MarketplaceName;
use super::status::ServiceStatus;
use super::template::TemplateId;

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

/// A project linked to a service: receives the template's exported env vars.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MarketplaceLink {
    pub project: ProjectId,
    pub target: EnvTarget,
}

/// One change applied to a service under the store's lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceChange {
    Status(ServiceStatus),
    Server { server: ServerId, port: u16 },
    Failed(String),
    Link(MarketplaceLink),
    Unlink { project: ProjectId, target: EnvTarget },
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
            .field("links", &self.links)
            .field("created_at", &self.created_at)
            .field("detail", &self.detail)
            .finish_non_exhaustive()
    }
}

impl MarketplaceService {
    pub fn apply(&mut self, change: ServiceChange) {
        match change {
            ServiceChange::Status(status) => {
                self.status = status;
                if !matches!(status, ServiceStatus::Failed) {
                    self.detail = None;
                }
            }
            ServiceChange::Server { server, port } => {
                self.server = Some(server);
                self.port = Some(port);
                self.status = ServiceStatus::Running;
                self.detail = None;
            }
            ServiceChange::Failed(detail) => {
                self.status = ServiceStatus::Failed;
                self.detail = Some(detail);
            }
            ServiceChange::Link(link) => {
                self.links.insert(link);
            }
            ServiceChange::Unlink { project, target } => {
                self.links.retain(|link| !(link.project == project && link.target == target));
            }
        }
    }

    /// Connection string for Self-Hosted Neon / Postgres-shaped templates.
    pub fn postgres_url(user: &str, password: &str, host: &str, port: u16, database: &str) -> String {
        format!("postgres://{user}:{password}@{host}:{port}/{database}")
    }
}
