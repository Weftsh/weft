//! How many replicas of an app's web process run on its server (decision 0035; `specs/tla/Replicas.tla` for
//! how they come and go safely). Enough that none has more than its target of requests in flight at the
//! busiest moment the router saw: added at once when load rises, removed one at a time once load has stayed low
//! for `SCALE_IN_AFTER`. Never fewer than one, never more than the server's memory fits; an app that wants more
//! than fit leaves its server short of room, which is what tells the server autoscaler to add a server.
//!
//! The target starts at `TARGET_IN_FLIGHT` and is learnt from the app's answers (decision 0170): how fast it
//! answers when no replica has more than one request at a time, and the busiest a replica was when its middle
//! answer took twice that. An app that answers slower as requests wait gets another replica before eight do.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Requests in flight one replica takes before another is wanted, until its answers teach otherwise.
pub const TARGET_IN_FLIGHT: u32 = 8;
/// The most replicas of one app on one server.
pub const MOST_REPLICAS: u32 = 8;
/// How long load must stay low before a replica is removed.
pub const SCALE_IN_AFTER: Duration = Duration::from_secs(60);
/// Answers counted before their middle one is believed.
pub const MIN_ANSWERED: u64 = 10;
/// An app's middle answer reads as slower only once it takes at least this long, however fast it was alone.
pub const SLOWER_FLOOR: Duration = Duration::from_millis(50);

/// How many replicas to run, and whether the server is short of room for what the load wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplicaDecision {
    pub replicas: u32,
    pub short_of_room: bool,
}

/// What the router saw of one app's answers over the windows of a report.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answers {
    /// Answers the app's replicas gave.
    pub answered: u64,
    /// How long the middle one took to start, in microseconds.
    pub median_us: u64,
    /// The most requests one replica had in flight at once.
    pub busiest_replica: u32,
}

/// What an app's answers taught: how fast it answers when no replica has more than one request at a time, and
/// how many in flight one replica takes before its answers slow down.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Learnt {
    #[serde(default)]
    pub calm: Option<Answers>,
    #[serde(default)]
    pub target_in_flight: Option<u32>,
}

impl Learnt {
    /// Requests in flight one replica takes before another is wanted.
    pub fn target(&self) -> u32 {
        self.target_in_flight.unwrap_or(TARGET_IN_FLIGHT).clamp(1, TARGET_IN_FLIGHT)
    }

    /// What `answers`, given while the app ran `replicas`, teaches. Answers given one at a time are its calm
    /// speed; answers whose middle one took twice that, with a replica busier than one, lower the target below
    /// that replica's busiest. On one replica, answers given one at a time forget the target: it is learnt
    /// again at the next rise.
    #[must_use]
    pub fn learn(self, answers: Option<Answers>, replicas: u32) -> Self {
        let Some(answers) = answers.filter(|answers| answers.answered >= MIN_ANSWERED) else { return self };
        if answers.busiest_replica <= 1 {
            let target_in_flight = if replicas <= 1 { None } else { self.target_in_flight };
            return Self { calm: Some(answers), target_in_flight };
        }
        match self.calm {
            Some(calm) if slower(calm, answers) => {
                let target = self.target().min(answers.busiest_replica - 1).max(1);
                Self { target_in_flight: Some(target), ..self }
            }
            _ => self,
        }
    }
}

/// Whether the middle answer took at least twice as long as when calm, and at least `SLOWER_FLOOR`.
fn slower(calm: Answers, now: Answers) -> bool {
    let floor = u64::try_from(SLOWER_FLOOR.as_micros()).unwrap_or(u64::MAX);
    now.median_us >= calm.median_us.saturating_mul(2).max(floor)
}

/// From `current` replicas, the busiest the app was lately (`peak_in_flight`, across its replicas), what one
/// replica takes (`target`), how long fewer replicas would have done (`calm_for`), and how many the server's
/// memory fits (`fits`).
pub fn replicas_for(
    current: u32,
    peak_in_flight: u32,
    target: u32,
    calm_for: Duration,
    fits: u32,
) -> ReplicaDecision {
    let room = fits.clamp(1, MOST_REPLICAS);
    let wanted = wanted(peak_in_flight, target);
    let needed = wanted.min(room);
    let current = current.clamp(1, room);
    let replicas = if needed > current {
        needed
    } else if needed < current && calm_for >= SCALE_IN_AFTER {
        current - 1
    } else {
        current
    };
    ReplicaDecision { replicas, short_of_room: wanted > room }
}

/// Whether load is low enough that one replica fewer would do, which starts the `calm_for` clock.
pub fn fewer_would_do(current: u32, peak_in_flight: u32, target: u32) -> bool {
    wanted(peak_in_flight, target) < current
}

fn wanted(peak_in_flight: u32, target: u32) -> u32 {
    peak_in_flight.div_ceil(target.clamp(1, TARGET_IN_FLIGHT)).max(1)
}

#[cfg(test)]
#[path = "replicas_tests.rs"]
mod tests;
