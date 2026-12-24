//! Placing an app on a server: by label and free memory (PRD, "Servers and placement"; decision 0024).
//!
//! One app runs on one server: a project's production is one app, its previews another. Among the online
//! servers that carry the label and have room, the one with the most free memory wins, so load spreads; ties
//! go to the lowest id, so placement is deterministic. A new app goes to a server with nothing to do before one that
//! is at work, however much memory that one has free (decision 0247). A placement, once made, stays
//! (`specs/tla/Placement.tla`): moving an app is the autoscaler's drain.

use std::collections::BTreeSet;

use crate::env::EnvTarget;
use crate::ids::{ProjectId, ServerId};
use crate::names::{NameError, ProjectSlug};
use crate::server::{Connection, ServerRecord, Standing};
use crate::time::Timestamp;

#[path = "memory.rs"]
mod memory;
pub use memory::{LEAST_MEMORY_MB, MOST_MEMORY_MB, MemoryFigure, MemoryFigureError, MemoryFigures};
#[path = "waits.rs"]
mod waits;
pub use waits::{Behind, WorksOn};

/// Memory set aside on its server for a project's production, until apps say what they need.
pub const PRODUCTION_MEMORY_MB: u64 = 512;
/// The same for its previews, which get tighter defaults (PRD).
pub const PREVIEW_MEMORY_MB: u64 = 256;
/// What a server whose agent cannot tell its memory is taken to have: room for anything, so apps spread over
/// such servers by what is already placed on them.
pub(crate) const UNKNOWN_MEMORY_MB: u64 = u64::MAX / 4;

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

    /// The labels placement reads: production apps go on `prod` servers, previews on `preview` ones, builds on
    /// `build` ones (decision 0094).
    pub const KNOWN: [&'static str; 3] = ["prod", "preview", "build"];

    /// `build`: the server builds its team's apps (decision 0094).
    pub fn build() -> Self {
        Self("build".to_owned())
    }

    /// What a server carries until the team labels it: every role, so one server does everything.
    pub fn every() -> BTreeSet<Self> {
        Self::KNOWN.into_iter().map(|label| Self(label.to_owned())).collect()
    }

    /// A team's labels for a server, comma or space separated: only the ones placement reads, and at least one.
    pub fn parse_set(text: &str) -> Result<BTreeSet<Self>, LabelError> {
        let names: Vec<&str> = text.split([',', ' ']).map(str::trim).filter(|s| !s.is_empty()).collect();
        if names.is_empty() {
            return Err(LabelError(String::new()));
        }
        names
            .into_iter()
            .map(|name| {
                let known = Self::KNOWN.contains(&name);
                known.then(|| Self(name.to_owned())).ok_or_else(|| LabelError(name.to_owned()))
            })
            .collect()
    }
}

/// A label placement does not read, or none at all (an empty string).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}", describe(&self.0))]
pub struct LabelError(pub String);

fn describe(label: &str) -> String {
    const TAKES: &str = "prod, preview and build apps, or some of them";
    if label.is_empty() {
        format!("say what the server takes: {TAKES}")
    } else {
        format!("`{label}` is not a server label: a server takes {TAKES}")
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

impl Need {
    /// What an app of this environment needs: production on a `prod` server, previews on a `preview` one.
    pub fn for_environment(environment: EnvTarget) -> Self {
        let (label, memory_mb) = match environment {
            EnvTarget::Production => ("prod", PRODUCTION_MEMORY_MB),
            EnvTarget::Preview => ("preview", PREVIEW_MEMORY_MB),
        };
        Self { label: ServerLabel(label.to_owned()), memory_mb }
    }
}

/// Where an app runs: the server a project's production, or its previews, are built and served on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    pub project: ProjectId,
    pub environment: EnvTarget,
    pub server: ServerId,
    /// What it sets aside on that server.
    pub memory_mb: u64,
    pub placed_at: Timestamp,
}

/// What the scheduler knows of each server: online by its agent's last call (and only while it stands active:
/// a draining or retired server takes no new apps), its labels, the memory its
/// agent reported, and what the apps placed on it set aside. `asking` is the server calling now: it is
/// online, and counted even before its first call is on record.
pub fn capacities(
    servers: &[ServerRecord],
    placements: &[Placement],
    asking: Option<&ServerId>,
    now: Timestamp,
) -> Vec<ServerCapacity> {
    let reserved = |id: &ServerId| placements.iter().filter(|p| &p.server == id).map(|p| p.memory_mb).sum();
    let capacity =
        |id: &ServerId, labels: BTreeSet<ServerLabel>, online: bool, memory_mb: Option<u64>| ServerCapacity {
            id: id.clone(),
            labels,
            online,
            memory_total_mb: memory_mb.unwrap_or(UNKNOWN_MEMORY_MB),
            memory_reserved_mb: reserved(id),
        };
    let mut known: Vec<ServerCapacity> = servers
        .iter()
        .map(|s| {
            let calling = Some(&s.id) == asking || s.connection(now) == Connection::Online;
            let online = calling && s.standing == Standing::Active;
            capacity(&s.id, s.labels.clone(), online, s.memory_mb)
        })
        .collect();
    if let Some(asking) = asking.filter(|id| !servers.iter().any(|s| &s.id == *id)) {
        known.push(capacity(asking, ServerLabel::every(), true, None));
    }
    known
}

/// Why no server was chosen, in terms a person can act on.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoPlacement {
    #[error("no server yet: connect one, and the build starts on it")]
    NoServers,
    #[error("no server has the label `{0}`: label a server, or connect one")]
    NoServerWithLabel(String),
    #[error("every server labelled `{0}` is offline or draining")]
    AllOffline(String),
    #[error("no server labelled `{label}` has {need_mb} MB free (the most free is {most_free_mb} MB)")]
    NotEnoughMemory { label: String, need_mb: u64, most_free_mb: u64 },
}

/// What a server is doing as a new app looks for one, in the order a new app goes to them (decision 0247).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Work {
    /// It holds no job and waits for no prebuild; a job may be queued for it.
    Nothing,
    /// A deploy of an app placed on it waits for its prebuild, made elsewhere (decision 0094).
    AwaitsPrebuild,
    /// It holds the live lease of a job, and asks for no other until that one has ended.
    HoldsJob,
}

/// Where an app that runs already goes: a move, a failover or a promote asks nobody who is at work.
pub fn place(need: &Need, servers: &[ServerCapacity]) -> Result<ServerId, NoPlacement> {
    place_new(need, servers, |_| Work::Nothing)
}

/// Where an app that was never placed goes: of the servers that take it, the one with the least to do, as `doing` says
/// of each, then the most free memory, then the lowest id.
pub fn place_new(
    need: &Need,
    servers: &[ServerCapacity],
    doing: impl Fn(&ServerId) -> Work,
) -> Result<ServerId, NoPlacement> {
    let chosen = servers.iter().filter(|server| server.fits(need)).min_by(|a, b| {
        let by_work = doing(&a.id).cmp(&doing(&b.id));
        by_work.then_with(|| b.free_mb().cmp(&a.free_mb())).then_with(|| a.id.cmp(&b.id))
    });
    if let Some(server) = chosen {
        return Ok(server.id.clone());
    }
    if servers.is_empty() {
        return Err(NoPlacement::NoServers);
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
