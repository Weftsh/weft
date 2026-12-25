//! Placing an app on a server: by label and free memory (PRD, "Servers and placement"; decision 0024).
//!
//! One app runs on one server: a project's production is one app, its previews another. Among the online
//! servers that carry the label and have room, the one with the most free memory wins, so load spreads; ties
//! go to the lowest id, so placement is deterministic. A new app goes to a server with nothing to do before one that
//! is at work, however much memory that one has free (decision 0247). How much an app needs is asked of each server, since
//! only a newer agent holds it to its project's figure (decision 0257). A placement, once made, stays
//! (`specs/tla/Placement.tla`): moving an app is the autoscaler's drain.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use crate::env::EnvTarget;
use crate::ids::{ProjectId, ServerId};
use crate::names::{NameError, ProjectSlug};
use crate::server::{Connection, ServerRecord, Standing};
use crate::time::Timestamp;

#[path = "memory.rs"]
mod memory;
pub use memory::{LEAST_MEMORY_MB, MOST_MEMORY_MB, MemoryFigure, MemoryFigureError, MemoryFigures};
#[path = "need.rs"]
mod need;
pub use need::Need;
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
    /// Whether its agent holds each app to the figure its project says (decision 0257).
    pub takes_memory: bool,
}

impl ServerCapacity {
    pub const fn free_mb(&self) -> u64 {
        self.memory_total_mb.saturating_sub(self.memory_reserved_mb)
    }

    fn fits(&self, need: &Need) -> bool {
        self.online && self.labels.contains(&need.label) && self.free_mb() >= need.memory_on(self)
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
    let capacity = |id: &ServerId, labels: BTreeSet<ServerLabel>, online: bool| ServerCapacity {
        id: id.clone(),
        labels,
        online,
        memory_total_mb: UNKNOWN_MEMORY_MB,
        memory_reserved_mb: reserved(id),
        takes_memory: false,
    };
    let mut known: Vec<ServerCapacity> = servers
        .iter()
        .map(|s| {
            let calling = Some(&s.id) == asking || s.connection(now) == Connection::Online;
            let online = calling && s.standing == Standing::Active;
            ServerCapacity {
                memory_total_mb: s.memory_mb.unwrap_or(UNKNOWN_MEMORY_MB),
                takes_memory: s.takes_memory,
                ..capacity(&s.id, s.labels.clone(), online)
            }
        })
        .collect();
    if let Some(asking) = asking.filter(|id| !servers.iter().any(|s| &s.id == *id)) {
        known.push(capacity(asking, ServerLabel::every(), true));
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
    /// Every agent that could take it is from before memory settings, where the app needs another amount than its own.
    #[error(
        "no server labelled `{label}` has {need_mb} MB free (the most free is {most_free_mb} MB), which is what an app \
         needs on an agent from before memory settings"
    )]
    NotEnoughOnOlderAgents { label: String, need_mb: u64, most_free_mb: u64 },
    /// Some are, and each kind of server has too little for what the app needs there.
    #[error(
        "no server labelled `{label}` has {need_mb} MB free (the most free is {most_free_mb} MB), and none whose agent \
         is from before memory settings has the {older_need_mb} MB it needs there (the most free is \
         {older_most_free_mb} MB)"
    )]
    NotEnoughOnEither {
        label: String,
        need_mb: u64,
        most_free_mb: u64,
        older_need_mb: u64,
        older_most_free_mb: u64,
    },
    /// The app has a server, which has too little for what its next deploy needs: `room_mb` counts what it has there.
    #[error("{}", stays_short(.app, *.environment, *.need_mb, .server, *.room_mb))]
    NotEnoughWhereItRuns {
        app: ProjectSlug,
        environment: EnvTarget,
        need_mb: u64,
        server: ServerId,
        room_mb: u64,
    },
}

fn stays_short(app: &ProjectSlug, of: EnvTarget, need_mb: u64, server: &ServerId, room_mb: u64) -> String {
    let (needs, runs, their) = match of {
        EnvTarget::Production => (format!("{app} needs"), "it runs", "its"),
        EnvTarget::Preview => (format!("{app}'s previews need"), "they run", "their"),
    };
    format!(
        "{needs} {need_mb} MB, and {server}, where {runs}, has room for {room_mb} MB: lower {their} memory, or make \
         room there"
    )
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

/// Where an app that was never placed goes, of the servers that take it, with what each is `doing`. One that holds a job
/// comes last (decision 0247), or an app could wait for ever behind it. Then come those whose agent holds the app to its
/// figure, where another would not (decision 0257). Then the least to do, the most free memory, the lowest id.
pub fn place_new(
    need: &Need,
    servers: &[ServerCapacity],
    doing: impl Fn(&ServerId) -> Work,
) -> Result<ServerId, NoPlacement> {
    let chosen = servers.iter().filter(|server| server.fits(need)).min_by_key(|server| {
        let work = doing(&server.id);
        let without_its_figure = need.comes_last_on(server.takes_memory);
        (work == Work::HoldsJob, without_its_figure, work, Reverse(server.free_mb()), &server.id)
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
    let online: Vec<&ServerCapacity> = labelled.into_iter().filter(|s| s.online).collect();
    if online.is_empty() {
        return Err(NoPlacement::AllOffline(label));
    }
    Err(need.not_met_by(&online))
}

#[cfg(test)]
#[path = "placement_tests.rs"]
mod tests;
