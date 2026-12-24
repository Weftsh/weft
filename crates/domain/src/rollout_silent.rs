//! What a server says of its apps after it took a release (decision 0069): that some which answered before no longer do.
//! It is unhealthy from then on, as one that went back is, and everything follows from that; but it still runs the
//! release, so one that took it once the rollout had finished, held back from nobody, is told to go back itself
//! (`BrokenNeverPassesCanary`, `LateGoesBack` in `specs/tla/AgentUpdateClaims.tla`).

use super::{Health, Rollout, Taken};
use crate::ids::ServerId;

impl Taken {
    /// Whether it said that the release broke its apps: it is unhealthy though it called in on it first, which one that
    /// went back, or was not heard in time, never did.
    pub(super) fn said_silent(&self) -> bool {
        self.health == Some(Health::Unhealthy) && self.healthy_at.is_some()
    }
}

impl Rollout {
    /// `server`, on `runs`, says at `now` that so many of its `apps` stopped answering after it took `version`. It counts
    /// within the server's hour on the release rolled out, and once: whether it turned unhealthy by it, which is what
    /// its team is told of (`broke_apps`).
    pub fn silent(
        &mut self,
        server: &ServerId,
        runs: &str,
        (version, apps): (&str, usize),
        now: u64,
    ) -> bool {
        let finished = self.finished_at;
        let Some(taken) = self.taken.get_mut(server).filter(|t| t.health == Some(Health::Healthy)) else {
            return false;
        };
        // The hour of every server that took it before the rollout finished was over by then, whatever this clock says.
        let in_its_hour = taken.hour_over().is_some_and(|over| now < over)
            && finished.is_none_or(|finished| taken.at >= finished);
        if apps == 0 || runs != self.version || version != self.version || !in_its_hour {
            return false;
        }
        taken.healthy_at.get_or_insert(taken.at);
        taken.health = Some(Health::Unhealthy);
        taken.detail =
            Some(format!("runs {version}, but {apps} app(s) that answered before it no longer do"));
        true
    }
}
