//! One marketplace template: declarative metadata a curated service ships as, so follow-on PRs add
//! templates without changing the marketplace contract.

use std::fmt;

use super::backup::{BackupCapability, Sha256Hex};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a template id is 1 to 40 lowercase letters, digits and hyphens, starting with a letter")]
pub struct TemplateIdError;

/// Catalog id: `neon`, `valkey`, `svix`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TemplateId(String);

impl TemplateId {
    pub fn parse(id: &str) -> Result<Self, TemplateIdError> {
        let first = id.chars().next().ok_or(TemplateIdError)?;
        let allowed = id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if id.is_empty() || id.len() > 40 || !allowed || !first.is_ascii_lowercase() {
            return Err(TemplateIdError);
        }
        Ok(Self(id.to_owned()))
    }

    /// Built-in catalog id. Every call site passes a literal held valid by `marketplace_tests`.
    pub(super) fn for_catalog(id: &'static str) -> Self {
        Self(id.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TemplateId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// How the agent knows the service is ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HealthCheck {
    /// TCP connect on this container port.
    Tcp { port: u16 },
    /// HTTP GET on this path and port; any 2xx is healthy.
    Http { port: u16, path: &'static str },
}

/// Container/image runtime the agent starts for an Available template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeSpec {
    /// OCI image reference, e.g. `postgres:16-alpine`.
    pub image: &'static str,
    /// Container port the service listens on.
    pub port: u16,
    /// Command override; empty keeps the image's ENTRYPOINT/CMD.
    pub command: &'static [&'static str],
    pub health: HealthCheck,
}

/// A config field the user may set at provision time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigField {
    pub key: &'static str,
    pub summary: &'static str,
    pub required: bool,
    pub default: Option<&'static str>,
}

/// An environment variable this template exports into a linked project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvExport {
    /// Name injected into the project, e.g. `DATABASE_URL`.
    pub name: &'static str,
    /// What the value is, for the catalog UI.
    pub summary: &'static str,
}

/// One curated service in the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceTemplate {
    pub id: TemplateId,
    pub name: &'static str,
    pub summary: &'static str,
    pub category: super::Category,
    pub status: super::TemplateStatus,
    /// Present when `status` is Available; absent for ComingSoon roadmap entries.
    pub runtime: Option<RuntimeSpec>,
    pub config: &'static [ConfigField],
    pub exports: &'static [EnvExport],
    pub backup: BackupCapability,
    /// Highlights a recommended default for its category.
    pub recommended: bool,
}

impl ServiceTemplate {
    /// Whether the team can have one now: `Available`, and nothing it still lacks.
    pub fn can_be_provisioned(&self) -> bool {
        self.status == super::TemplateStatus::Available && self.lacks().is_empty()
    }

    /// What it still lacks to be `Available`, of the conditions decision 0214 sets that can be read here. Changing the
    /// status alone makes nothing provisionable, and a test over the catalog fails.
    pub fn lacks(&self) -> Vec<&'static str> {
        let mut lacks = Vec::new();
        match &self.runtime {
            None => lacks.push("an image to run"),
            Some(runtime) if !runtime.is_pinned() => {
                lacks.push("its image pinned by digest (`name@sha256:...`)");
            }
            Some(_) => {}
        }
        lacks
    }
}

impl RuntimeSpec {
    /// Whether the image is named by what it is: a tag is whatever its publisher, or whoever has the publisher's account,
    /// points it at next.
    fn is_pinned(&self) -> bool {
        self.image.split_once("@sha256:").is_some_and(|(_, digest)| Sha256Hex::parse(digest).is_some())
    }
}
