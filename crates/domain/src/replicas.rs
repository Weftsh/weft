//! How many replicas of an app's web process run on its server (decision 0035; `specs/tla/Replicas.tla` for
//! how they come and go safely). Enough that none has more than `TARGET_IN_FLIGHT` requests at the busiest
//! moment the router saw: added at once when load rises, removed one at a time once load has stayed low for
//! `SCALE_IN_AFTER`. Never fewer than one, never more than the server's memory fits; an app that wants more than
//! fit leaves its server short of room, which is what tells the server autoscaler to add a server.

use std::time::Duration;

/// Requests in flight one replica takes before another is wanted.
pub const TARGET_IN_FLIGHT: u32 = 8;
/// The most replicas of one app on one server.
pub const MOST_REPLICAS: u32 = 8;
/// How long load must stay low before a replica is removed.
pub const SCALE_IN_AFTER: Duration = Duration::from_secs(60);

/// How many replicas to run, and whether the server is short of room for what the load wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplicaDecision {
    pub replicas: u32,
    pub short_of_room: bool,
}

/// From `current` replicas, the busiest the app was lately (`peak_in_flight`, across its replicas), how long
/// fewer replicas would have done (`calm_for`), and how many the server's memory fits (`fits`).
pub fn replicas_for(current: u32, peak_in_flight: u32, calm_for: Duration, fits: u32) -> ReplicaDecision {
    let room = fits.clamp(1, MOST_REPLICAS);
    let wanted = peak_in_flight.div_ceil(TARGET_IN_FLIGHT).max(1);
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
pub fn fewer_would_do(current: u32, peak_in_flight: u32) -> bool {
    peak_in_flight.div_ceil(TARGET_IN_FLIGHT).max(1) < current
}

#[cfg(test)]
#[path = "replicas_tests.rs"]
mod tests;
