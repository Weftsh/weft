//! A server that was told to take a release and could not get it (decision 0069): the releases' host was down, what
//! came was cut short, or the server's disk would not hold it. That is no word on the release, which nobody there has
//! run: the server has not taken it, asks for it again by itself, later each time, and is held against nobody.
//!
//! Nor does anybody else wait for it to get there, which may be never, and is for that server alone to say. While a
//! team has a server that could not get the release, what its servers try holds back that team's others and no other
//! team's. `specs/tla/AgentUpdateFetch.tla`.

use std::collections::BTreeSet;

use super::{Health, Rollout, Taken};
use crate::ids::{ServerId, TeamId};
use crate::text::without_nul;

impl Taken {
    /// Whether nothing more is to come of it: it runs the release, or could not.
    pub(super) fn is_judged(&self) -> bool {
        matches!(self.health, Some(Health::Healthy | Health::Unhealthy))
    }

    /// Whether it was told to take the release and has not said yet how that went.
    pub(super) fn is_trying(&self) -> bool {
        matches!(self.health, None | Some(Health::Retaking))
    }

    /// Told at `at` to take the release, running `previous`: that changes something only for one that could not get it.
    pub(super) fn told_again(&mut self, previous: &str, at: u64) {
        if self.health == Some(Health::Unfetched) {
            self.health = Some(Health::Retaking);
            previous.clone_into(&mut self.previous);
            self.at = at;
        }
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

    /// The servers that took the release, as every team's wait on them: those that run it or could not, and those
    /// trying it, but for a team's that has one it could not get to.
    pub(super) fn took_it(&self) -> impl Iterator<Item = (&ServerId, &Taken)> {
        let lacks = |t: &&Taken| matches!(t.health, Some(Health::Unfetched | Health::Retaking));
        let cut_off: BTreeSet<&TeamId> = self.taken.values().filter(lacks).map(|t| &t.team).collect();
        self.taken.iter().filter(move |(_, t)| t.is_judged() || (t.is_trying() && !cut_off.contains(&t.team)))
    }

    /// Whether a server of `team` may take the release in the place of one that does not: nobody has taken it for
    /// `QUIET_SECONDS`. After the releases' host was away for long, when every team has a server that could not get it,
    /// they still go one after another, as nobody of any team is trying it; or, where another team's never stop
    /// trying, an hour after this team's last was told.
    pub(super) fn stands_in(&self, team: &TeamId, now: u64) -> bool {
        let told = self.taken.iter().filter(|(_, t)| t.health != Some(Health::Unfetched));
        let ours = self.taken.iter().filter(|(_, t)| t.team == *team);
        self.quiet(told, now) || self.quiet(self.took_it().chain(ours), now)
    }
}

#[cfg(test)]
#[path = "rollout_unfetched_tests.rs"]
mod tests;
