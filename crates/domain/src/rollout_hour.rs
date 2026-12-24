//! The hour a release runs on the servers of one stage before the next stage's take it (decision 0069): time to see that
//! something is wrong. Each server's own counts from its first call on the release. The quiet hour, after which others
//! stand in for a server that never asks and the rollout has finished, begins only as the last of those ends
//! (`EachStageLastsItsHour`, `NobodyBeyondInTheHour`, `LastStageLastsAnHour` in `specs/tla/AgentUpdateClaims.tla`).

use super::{Health, Moved, QUIET_SECONDS, Rollout, RolloutError, SOAK_SECONDS, Stage, Taken};
use crate::ids::ServerId;

/// `seconds` as a person reads how long is left: whole minutes, the last begun one among them.
pub(super) fn in_minutes(seconds: u64) -> String {
    match seconds.div_ceil(60) {
        1 => "1 minute".to_owned(),
        minutes => format!("{minutes} minutes"),
    }
}

impl Taken {
    /// When a server that called in on the release has run it for an hour, or would have: one that says in it that its
    /// apps are silent ends it no sooner.
    pub(super) fn hour_over(&self) -> Option<u64> {
        let unkept = (self.health == Some(Health::Healthy)).then_some(self.at);
        let first_call = self.healthy_at.or(unkept)?.max(self.at);
        Some(first_call.saturating_add(SOAK_SECONDS))
    }
}

impl Rollout {
    /// Whether `QUIET_SECONDS` went by with nothing new: nobody took the release, no server's hour ended, and none that
    /// took it has yet to say how it went (as after the control planes were away for long).
    pub(super) fn quiet(&self, now: u64) -> bool {
        let last = self.taken.values().map(|t| t.hour_over().unwrap_or(t.at)).fold(self.started_at, u64::max);
        self.taken.values().all(|t| t.health.is_some()) && now >= last.saturating_add(QUIET_SECONDS)
    }

    /// Whether the rollout had finished before a server that takes the release at `at`: it is quiet, and was as long in
    /// its last stage, which may have begun in a quiet hour.
    pub(super) fn finishes(&self, at: u64) -> bool {
        let began = self.stage_at.unwrap_or(self.started_at);
        self.stage == Stage::All
            && self.finished_at.is_none()
            && self.quiet(at)
            && at >= began.saturating_add(QUIET_SECONDS)
    }

    /// Moves to the next stage once every server the current stage reaches, among those the rollout moves
    /// (`moves`), has taken the release and run it for an hour, as has every other server that took it. Servers of
    /// the teams it is held back from are not waited for.
    pub fn advance(&mut self, moved: &[Moved], now: u64) -> Result<Stage, RolloutError> {
        if self.halted {
            return Err(RolloutError::Halted);
        }
        let next = self.stage.next().ok_or(RolloutError::Complete)?;
        let held_back = self.held_back();
        let took = || self.taken.values().filter(|t| !held_back.contains(&t.team));
        let hours: Vec<u64> = took().filter_map(Taken::hour_over).collect();
        let mut waiting = took().count() - hours.len();
        let reached: Vec<&ServerId> = self.reached(moved, &held_back).collect();
        if self.quiet(now) {
            // Others stand in for those it reaches that never take it: as many of them.
            waiting = waiting.max(reached.len().saturating_sub(hours.len()));
        } else {
            waiting += reached.iter().filter(|s| !self.taken.contains_key(**s)).count();
        }
        if waiting > 0 || hours.is_empty() {
            return Err(RolloutError::Waiting { waiting });
        }
        let left: Vec<u64> = hours.iter().filter(|over| **over > now).map(|over| over - now).collect();
        if let Some(seconds) = left.iter().copied().max() {
            return Err(RolloutError::InTheirHour { waiting: left.len(), seconds });
        }
        self.stage = next;
        self.stage_at = Some(now);
        Ok(next)
    }
}
