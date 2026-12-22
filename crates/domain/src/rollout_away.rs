//! What a rollout holds against a server only while there was a control plane to call (decision 0069). A server that
//! takes a release has ten minutes to call in on it, and goes back by itself when no claim of its is answered for
//! five: a control plane that was stopped or cut off meanwhile is no fault of the release's, nor of the server's.

use super::{Health, Moved, QUIET_SECONDS, Rollout, TAKE_WITHIN_SECONDS, Taken};
use crate::ids::ServerId;

/// The longest a control plane that servers reach goes without a claim: they ask again as each is answered, held twenty
/// seconds at most.
pub const LISTENING_GAP_SECONDS: u64 = 60;

/// How long after this control plane first heard a claim a server's silence counts whatever gaps there were: where few
/// servers call (the others building, or calling another control plane), the claims stop now and then with nothing wrong,
/// and a release nobody comes back on must not go to the next server for that.
const SILENT_SECONDS: u64 = 3 * TAKE_WITHIN_SECONDS;

/// The least time a release is on trial before the agent goes back for want of a claim answered.
const TRIAL_SECONDS: u64 = 300;

/// When the claims a control plane hears began, with no gap in them longer than `LISTENING_GAP_SECONDS`: that they came
/// is what shows it was there to be called. It holds, as long, whether the release that control plane names was ever the one
/// rolled out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Listening {
    began: u64,
    last: Option<u64>,
    first: Option<u64>,
    named: bool,
}

impl Listening {
    /// Hears a claim at `now`, in seconds: when the claims began that it is one of.
    pub fn heard(&mut self, now: u64) -> u64 {
        self.began = self.since(now);
        self.first.get_or_insert(now);
        self.last = Some(now.max(self.last.unwrap_or(0)));
        self.began
    }

    /// When the claims began that one at `now` would be one of: `now`, after a gap or before the first.
    pub fn since(&self, now: u64) -> u64 {
        let goes_on = self.last.is_some_and(|last| now <= last.saturating_add(LISTENING_GAP_SECONDS));
        if goes_on { self.began } else { now }
    }

    /// Whether a server that took a release at `taken` has had its time to call in on it by `now`.
    fn over(&self, taken: u64, now: u64) -> bool {
        let first = self.first.unwrap_or(now);
        let heard = now >= taken.max(self.since(now)).saturating_add(TAKE_WITHIN_SECONDS);
        heard || now >= taken.max(first).saturating_add(SILENT_SECONDS)
    }

    /// The rollout in the store is of the release this control plane names.
    pub fn name(&mut self) {
        self.named = true;
    }

    /// Whether it ever was, since this control plane started. Another release found there after that was named after its
    /// own; one found there before is what its own takes the place of.
    pub fn named(&self) -> bool {
        self.named
    }
}

impl Rollout {
    /// `server` went back from `version` because no claim of its was answered. True when that is not the release's
    /// doing, so it is offered it again: the control plane was not there to answer after the server took it
    /// (`listening_since`, when the calls it now hears began). Once for each server, as one that is a control plane's
    /// only one looks the same when it is its own release that cannot reach it.
    pub fn excuse(&mut self, server: &ServerId, version: &str, now: u64, listening_since: u64) -> bool {
        let Some(taken) = self.taken.get(server).filter(|t| t.health.is_none()) else { return false };
        if version != self.version || self.halted || self.held_back().contains(&taken.team) {
            return false;
        }
        if taken.detail.is_some() {
            // The word it was excused for, said again as its answer was lost: another trial takes longer.
            return now < taken.at.saturating_add(TRIAL_SECONDS);
        }
        let away = listening_since > taken.at;
        if away && let Some(taken) = self.taken.get_mut(server) {
            taken.at = now;
            taken.detail = Some(format!("took {version} as the control plane was away: offered it again"));
        }
        away
    }

    /// With no server to move, nobody is waited for: the time a rollout gives the first of them (`QUIET_SECONDS`, after
    /// which whichever asks stands in for it) is counted from when there is one. Begun afresh halfway through, so that a
    /// store hears of it now and then and not at every claim.
    pub fn idle(&mut self, moved: &[Moved], now: u64) {
        let nobody = moved.is_empty() && self.taken.is_empty() && !self.halted;
        if nobody && now >= self.started_at.saturating_add(QUIET_SECONDS / 2) {
            self.started_at = now;
        }
    }

    /// Counts as unhealthy every server that took the release and has not called in on it within
    /// `TAKE_WITHIN_SECONDS`, counted while there was a control plane to call (`listening`), or in three times that.
    pub fn overdue(&mut self, now: u64, listening: &Listening) {
        let detail = format!("took {} and has not called in on it within ten minutes", self.version);
        let late = |t: &&mut Taken| t.health.is_none() && listening.over(t.at, now);
        for taken in self.taken.values_mut().filter(late) {
            taken.health = Some(Health::Unhealthy);
            taken.detail = Some(detail.clone());
        }
    }
}

#[cfg(test)]
#[path = "rollout_away_tests.rs"]
mod tests;
