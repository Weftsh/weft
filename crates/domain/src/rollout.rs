//! Staged agent updates (PRD, "SSH and the agent"): a signed release reaches 1% of servers, then 10%, then
//! all of them, advancing only when every updated server in the current stage reports healthy. One
//! unhealthy report halts the rollout, as does the kill switch, and halted servers return to the version
//! they ran before. `specs/tla/AgentUpdate.tla` models agents updating, reporting and rolling back at once.

use std::collections::BTreeMap;

use crate::ids::ServerId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    Canary,
    Early,
    All,
}

impl Stage {
    /// The share of servers this stage reaches, in percent.
    pub const fn percent(self) -> u8 {
        match self {
            Self::Canary => 1,
            Self::Early => 10,
            Self::All => 100,
        }
    }

    const fn next(self) -> Option<Self> {
        match self {
            Self::Canary => Some(Self::Early),
            Self::Early => Some(Self::All),
            Self::All => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    Healthy,
    Unhealthy,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RolloutError {
    #[error("the rollout is halted")]
    Halted,
    #[error("every stage is done")]
    Complete,
    #[error("{waiting} updated server(s) in this stage have not reported healthy yet")]
    Waiting { waiting: usize },
}

/// Where a server falls in every rollout, 0 to 99: stable, so the same servers go first each time and a
/// server's place does not change between releases.
pub fn cohort(server: &ServerId) -> u8 {
    let hash =
        server.as_str().bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    u8::try_from(hash % 100).unwrap_or(0)
}

/// One release's progress through the stages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rollout {
    pub version: String,
    pub stage: Stage,
    pub halted: bool,
    /// What each server that took the release reported (none yet: it is still starting).
    updated: BTreeMap<ServerId, Option<Health>>,
}

impl Rollout {
    pub fn new(version: impl Into<String>) -> Self {
        Self { version: version.into(), stage: Stage::Canary, halted: false, updated: BTreeMap::new() }
    }

    /// Whether `server` should take the release now.
    pub fn reaches(&self, server: &ServerId) -> bool {
        !self.halted && cohort(server) < self.stage.percent()
    }

    /// Records that `server` took the release.
    pub fn updated(&mut self, server: &ServerId) {
        self.updated.entry(server.clone()).or_insert(None);
    }

    /// Records a health report. One unhealthy server halts the whole rollout.
    pub fn report(&mut self, server: &ServerId, health: Health) {
        if let Some(entry) = self.updated.get_mut(server) {
            *entry = Some(health);
        }
        if health == Health::Unhealthy {
            self.halted = true;
        }
    }

    /// The kill switch: no server takes the release any more, and those that did go back.
    pub fn kill(&mut self) {
        self.halted = true;
    }

    /// Whether `server` should return to the version it ran before.
    pub fn rolls_back(&self, server: &ServerId) -> bool {
        self.halted && self.updated.contains_key(server)
    }

    /// Moves to the next stage once every updated server has reported healthy.
    pub fn advance(&mut self) -> Result<Stage, RolloutError> {
        if self.halted {
            return Err(RolloutError::Halted);
        }
        let next = self.stage.next().ok_or(RolloutError::Complete)?;
        let waiting = self.updated.values().filter(|h| **h != Some(Health::Healthy)).count();
        if waiting > 0 || self.updated.is_empty() {
            return Err(RolloutError::Waiting { waiting });
        }
        self.stage = next;
        Ok(next)
    }
}

#[cfg(test)]
#[path = "rollout_tests.rs"]
mod tests;
