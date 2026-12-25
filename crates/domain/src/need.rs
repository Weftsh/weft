//! How much memory an app needs on a given server (decision 0257): the figure its project says where the agent takes
//! figures, and 512 MB for production or 256 for previews on an agent from before them, which holds the app to that.

use super::{
    MemoryFigures, NoPlacement, PREVIEW_MEMORY_MB, PRODUCTION_MEMORY_MB, ServerCapacity, ServerLabel,
};
use crate::env::EnvTarget;

/// What an app needs from a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub label: ServerLabel,
    /// What it needs where the agent takes figures.
    pub memory_mb: u64,
    /// What it needs on an agent from before them. Private, so that nobody outside sets the one and forgets the other.
    older_agent_mb: u64,
}

impl Need {
    /// What an app of this environment needs: production on a `prod` server, previews on a `preview` one.
    pub fn for_environment(environment: EnvTarget) -> Self {
        let (label, memory_mb) = match environment {
            EnvTarget::Production => ("prod", PRODUCTION_MEMORY_MB),
            EnvTarget::Preview => ("preview", PREVIEW_MEMORY_MB),
        };
        Self { label: ServerLabel(label.to_owned()), memory_mb, older_agent_mb: memory_mb }
    }

    /// What an app of this environment needs when its project says `figures`.
    #[must_use]
    pub fn by_figures(environment: EnvTarget, figures: &MemoryFigures) -> Self {
        Self { memory_mb: figures.megabytes(environment), ..Self::for_environment(environment) }
    }

    /// What an app that runs already asks for as it moves: the amount it has set aside, on every server alike, whatever
    /// its agent takes.
    #[must_use]
    pub fn set_aside(environment: EnvTarget, memory_mb: u64) -> Self {
        Self { memory_mb, older_agent_mb: memory_mb, ..Self::for_environment(environment) }
    }

    /// What an app that runs with `memory_mb` set aside needs on another server: that where the agent takes figures,
    /// and what an agent from before them holds it to elsewhere.
    #[must_use]
    pub fn running_with(environment: EnvTarget, memory_mb: u64) -> Self {
        Self { memory_mb, ..Self::for_environment(environment) }
    }

    /// The megabytes it needs on `server`.
    #[must_use]
    pub const fn memory_on(&self, server: &ServerCapacity) -> u64 {
        self.memory_by_agent(server.takes_memory)
    }

    /// The megabytes it needs on a server whose agent takes figures, or does not.
    const fn memory_by_agent(&self, takes_memory: bool) -> u64 {
        if takes_memory { self.memory_mb } else { self.older_agent_mb }
    }

    /// The same where the autoscaler moves or spreads it: `None` where the agent would hold it to less than it has,
    /// since no balance of load is worth that (decision 0257, choice 7).
    #[must_use]
    pub fn never_less(&self, takes_memory: bool) -> Option<u64> {
        Some(self.memory_by_agent(takes_memory)).filter(|there| *there >= self.memory_mb)
    }

    /// Whether it goes to such a server only where none that takes its figure has room for it.
    pub(crate) const fn comes_last_on(&self, takes_memory: bool) -> bool {
        self.differs_by_agent() && !takes_memory
    }

    /// Whether it needs another amount on an agent that takes figures than on one that does not.
    const fn differs_by_agent(&self) -> bool {
        self.memory_mb != self.older_agent_mb
    }

    /// Why none of `online`, the servers that carry its label and are online, has the memory for it.
    pub(super) fn not_met_by(&self, online: &[&ServerCapacity]) -> NoPlacement {
        let most_free = |servers: &[&ServerCapacity]| servers.iter().map(|s| s.free_mb()).max().unwrap_or(0);
        let label = self.label.as_str().to_owned();
        let (newer, older): (Vec<_>, Vec<_>) = online.iter().copied().partition(|s| s.takes_memory);
        if older.is_empty() || !self.differs_by_agent() {
            return NoPlacement::NotEnoughMemory {
                label,
                need_mb: self.memory_mb,
                most_free_mb: most_free(online),
            };
        }
        let (older_need_mb, older_most_free_mb) = (self.older_agent_mb, most_free(&older));
        if newer.is_empty() {
            return NoPlacement::NotEnoughOnOlderAgents {
                label,
                need_mb: older_need_mb,
                most_free_mb: older_most_free_mb,
            };
        }
        let (need_mb, most_free_mb) = (self.memory_mb, most_free(&newer));
        NoPlacement::NotEnoughOnEither { label, need_mb, most_free_mb, older_need_mb, older_most_free_mb }
    }
}

#[cfg(test)]
#[path = "need_tests.rs"]
mod tests;
