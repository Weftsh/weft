//! A failed server's apps started on its team's other servers (decision 0177, `specs/tla/ServerFailover.tla`): when
//! a server's agent counts as quiet, how long a control plane waits after it starts, and where each app goes.
//!
//! A server has failed when its agent is quiet and its router does not answer from outside; the second is asked by
//! the application, which probes the router, and a server whose agent never said where it is reached is judged on
//! its agent alone. Each move is made by the store's compare-and-set, judged as the store holds things then: a plan
//! is what a control plane read, and the store may refuse any step of it.

use std::time::Duration;

use crate::env::EnvTarget;
use crate::ids::ServerId;
use crate::moves::{Move, with_bookings};
use crate::placement::{Need, NoPlacement, Placement, capacities, place};
use crate::server::{ServerRecord, Standing};
use crate::time::Timestamp;

/// A server whose agent has not called for this long has failed, if its router does not answer either. A healthy
/// agent calls at least every twenty seconds: its claim is held at most that long, and while it builds it renews
/// its lease every ten (decision 0074).
pub const FAIL_AFTER: Duration = Duration::from_secs(30);

/// How long a control plane that has just started fails nothing over. After an outage of every control plane, every
/// agent has been quiet; within this, each one that can call has called.
pub const FAILOVER_GRACE: Duration = Duration::from_secs(60);

/// The last call at or before which an agent counts as quiet at `now`.
pub fn cutoff(now: Timestamp) -> Timestamp {
    now.minus(FAIL_AFTER)
}

/// Whether `server`'s agent has been quiet for `FAIL_AFTER`, the server still in the pool. A retired server runs
/// nothing and is never failed over.
pub fn quiet(server: &ServerRecord, now: Timestamp) -> bool {
    server.standing != Standing::Retired && server.last_seen <= cutoff(now)
}

/// Whether a control plane that started at `started` still waits before it fails anything over.
pub fn in_grace(started: Timestamp, now: Timestamp) -> bool {
    now.since(started) < FAILOVER_GRACE
}

/// Why no answer came when the control plane asked a quiet server's router (decision 0177): its agent never said
/// where it is reached, or what the probe found, in its own words: no answer in time, a refused connection, or an
/// address the control plane does not ask, which it never asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unanswered {
    NoAddress,
    Failed(String),
}

impl Unanswered {
    /// Why, in a few words: that it never said where its router is reached, or what the probe found.
    pub fn reason(&self) -> &str {
        match self {
            Self::NoAddress => "it never said where its router is reached",
            Self::Failed(why) => why,
        }
    }
}

/// What a failover pass does with one app placed on a failed server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failover {
    /// Start it on `to`.
    Move { app: Placement, to: ServerId },
    /// Leave it where it is, for want of a server fit for it: why, as placement says.
    Stay { app: Placement, why: NoPlacement },
}

/// Where the apps placed on `failed` go: each where placement would put it (decision 0024), among its team's servers
/// that stand active and whose agents are not quiet, counting the room booked moves hold and the room each app
/// before it takes. Production comes before previews, so a team short of room keeps production serving first.
pub fn plan(
    failed: &ServerRecord,
    servers: &[ServerRecord],
    placements: &[Placement],
    moves: &[Move],
    now: Timestamp,
) -> Vec<Failover> {
    let team: Vec<ServerRecord> = servers.iter().filter(|s| s.team == failed.team).cloned().collect();
    let mut room = with_bookings(capacities(&team, placements, None, now), moves);
    for capacity in &mut room {
        let calling = team.iter().any(|s| s.id == capacity.id && !quiet(s, now));
        capacity.online = capacity.online && calling && capacity.id != failed.id;
    }
    let mut apps: Vec<&Placement> = placements.iter().filter(|p| p.server == failed.id).collect();
    apps.sort_by(|a, b| {
        let first = |p: &Placement| p.environment != EnvTarget::Production;
        first(a).cmp(&first(b)).then_with(|| a.project.cmp(&b.project))
    });
    apps.into_iter()
        .map(|app| {
            let need = Need { memory_mb: app.memory_mb, ..Need::for_environment(app.environment) };
            match place(&need, &room) {
                Ok(to) => {
                    if let Some(target) = room.iter_mut().find(|c| c.id == to) {
                        target.memory_reserved_mb = target.memory_reserved_mb.saturating_add(app.memory_mb);
                    }
                    Failover::Move { app: app.clone(), to }
                }
                Err(why) => Failover::Stay { app: app.clone(), why },
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "failover_tests.rs"]
mod tests;
