//! A server that was told to take a release and could not get it (decision 0069): the releases' host was down, what
//! came was cut short, or the server's disk would not hold it. That is no word on the release, which nobody there has
//! run: the server has not taken it, asks for it again by itself, later each time, and is held against nobody.
//! `specs/tla/AgentUpdateFetch.tla`.

use super::{Health, Rollout, Taken};
use crate::ids::ServerId;
use crate::text::without_nul;

impl Taken {
    /// Whether nothing more is to come of it: it runs the release, or could not.
    pub(super) fn is_judged(&self) -> bool {
        matches!(self.health, Some(Health::Healthy | Health::Unhealthy))
    }

    /// Whether it has the release, or was told to take it and has not said that it could not get it.
    pub(super) fn is_taken(&self) -> bool {
        self.health != Some(Health::Unfetched)
    }
}

impl Rollout {
    /// `server` says it could not get `version`, and why. True when it is this release, which it is then told of only
    /// once it no longer says so: it waits by itself before it asks again.
    pub fn unfetched(&mut self, server: &ServerId, version: &str, why: &str) -> bool {
        if version != self.version {
            return false;
        }
        if let Some(taken) = self.taken.get_mut(server).filter(|t| !t.is_judged()) {
            taken.health = Some(Health::Unfetched);
            taken.detail =
                Some(without_nul(format!("could not get {version}, and asks again by itself: {why}")));
        }
        true
    }

    /// The servers that took it, in every count of them: those that could not get it are not among them.
    pub(super) fn took_it(&self) -> impl Iterator<Item = (&ServerId, &Taken)> {
        self.taken.iter().filter(|(_, t)| t.is_taken())
    }
}

#[cfg(test)]
#[path = "rollout_unfetched_tests.rs"]
mod tests;
