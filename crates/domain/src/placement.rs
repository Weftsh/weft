//! Placing an app on a server: by label and free memory (PRD, "Servers and placement").
//!
//! One app runs on one server. Among the online servers that carry the label and have room, the one with
//! the most free memory wins, so load spreads; ties go to the lowest id, so placement is deterministic.

use std::collections::BTreeSet;

use crate::ids::ServerId;
use crate::names::{NameError, ProjectSlug};

/// A label a team puts on servers: `prod`, `preview`, `build`. Same rules as a project name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ServerLabel(String);

impl ServerLabel {
    pub fn parse(label: &str) -> Result<Self, NameError> {
        ProjectSlug::parse(label).map(|slug| Self(slug.as_str().to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What the scheduler knows about a server when it places an app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerCapacity {
    pub id: ServerId,
    pub labels: BTreeSet<ServerLabel>,
    pub online: bool,
    pub memory_total_mb: u64,
    /// Memory promised to apps already placed (their limits, not their current use).
    pub memory_reserved_mb: u64,
}

impl ServerCapacity {
    pub const fn free_mb(&self) -> u64 {
        self.memory_total_mb.saturating_sub(self.memory_reserved_mb)
    }

    fn fits(&self, need: &Need) -> bool {
        self.online && self.labels.contains(&need.label) && self.free_mb() >= need.memory_mb
    }
}

/// What an app needs from a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub label: ServerLabel,
    pub memory_mb: u64,
}

/// Why no server was chosen, in terms a person can act on.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoPlacement {
    #[error("no server has the label `{0}`: label a server, or connect one")]
    NoServerWithLabel(String),
    #[error("every server labelled `{0}` is offline")]
    AllOffline(String),
    #[error("no server labelled `{label}` has {need_mb} MB free (the most free is {most_free_mb} MB)")]
    NotEnoughMemory { label: String, need_mb: u64, most_free_mb: u64 },
}

pub fn place(need: &Need, servers: &[ServerCapacity]) -> Result<ServerId, NoPlacement> {
    let chosen = servers
        .iter()
        .filter(|server| server.fits(need))
        .max_by(|a, b| a.free_mb().cmp(&b.free_mb()).then_with(|| b.id.cmp(&a.id)));
    if let Some(server) = chosen {
        return Ok(server.id.clone());
    }
    let labelled: Vec<&ServerCapacity> = servers.iter().filter(|s| s.labels.contains(&need.label)).collect();
    let label = need.label.as_str().to_owned();
    if labelled.is_empty() {
        return Err(NoPlacement::NoServerWithLabel(label));
    }
    let online: Vec<&&ServerCapacity> = labelled.iter().filter(|s| s.online).collect();
    if online.is_empty() {
        return Err(NoPlacement::AllOffline(label));
    }
    let most_free_mb = online.iter().map(|s| s.free_mb()).max().unwrap_or(0);
    Err(NoPlacement::NotEnoughMemory { label, need_mb: need.memory_mb, most_free_mb })
}

#[cfg(test)]
#[path = "placement_tests.rs"]
mod tests;
