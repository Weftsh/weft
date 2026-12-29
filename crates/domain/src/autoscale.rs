//! Autoscaling the server pool (PRD, "Autoscaling"): servers, not replicas.
//!
//! The policy is a pure function of what the pool looks like now. Its decisions are applied later, possibly
//! by another control-plane instance, so every decision is re-checked against the pool at apply time with
//! `still_valid` (a compare-and-set in the store). `specs/tla/Autoscaler.tla` models two instances deciding
//! and applying at once, and breaks when the re-check is skipped.
//!
//! The signals (decision 0093): memory the apps set aside and apps waiting for a server, as decision 0025 had, room
//! kept for one more production app (the warm spare), and each server's load (`crate::autoscale_load`): its CPU, and
//! its apps' requests and how long their answers take, held for some minutes or forecast from their trend. A busy
//! server's production spreads to a quiet server that takes spreads, and any other app moves to a quiet server
//! labelled for it with room (`crate::autoscale_spread`); with none, a server is added for it. A production's newest
//! spread ends once its servers are quiet (decision 0178). Where it would hold for any of this, steady or at the limit, an
//! app may still move to even a full and an empty server out (`crate::autoscale_even`, decision 0246).

use std::collections::BTreeSet;
use std::time::Duration;

use crate::autoscale_even::{may_even, or_even};
use crate::autoscale_load::{ServerLoad, cpu_used};
use crate::autoscale_spread::{busy_ones, ending, made_for_nothing, may_end, may_spread, relief};
pub use crate::autoscale_spread::{hangs_on, spreading};
use crate::connect::{Arch, known_to_differ};
use crate::env::EnvTarget;
use crate::ids::{ProjectId, ServerId};
use crate::moves::MoveCause;
use crate::placement::{Need, PRODUCTION_MEMORY_MB, ServerLabel};
use crate::spreads::Spread;
use crate::time::Timestamp;

#[path = "autoscale_limit.rs"]
mod limit;
pub use limit::PoolLimit;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoolState {
    /// Created at the provider; cloud-init is installing the agent.
    Provisioning,
    /// Takes new apps.
    Active,
    /// Takes no new apps; its apps are being moved off before it is destroyed.
    Draining,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolServer {
    pub id: ServerId,
    pub state: PoolState,
    /// Made by Weft in a cloud account, so it may be drained and destroyed; a server connected over SSH is
    /// the team's, and only ever adds capacity.
    pub removable: bool,
    /// Whether its apps may move to another server (decision 0071): not while one is a production whose custom
    /// domain reaches it by this server's address, which only the domain's owner can point elsewhere, nor while one has
    /// its only build here, or a deploy that waits for memory (decision 1846).
    pub movable: bool,
    /// Kept for its team's edge (`EdgeRecord::keeps`, decision 0086). Removing one it names, as the holder of the edge
    /// address or the one standing by, would leave the address with one server, or none, until a look at the edge finds
    /// another; and one the address may still be routed to passes on the visitors who arrive there.
    pub edge: bool,
    /// Whether a production may spread to it (decision 0178): labelled for production, and its agent says it takes
    /// spreads.
    pub takes_spreads: bool,
    /// Whether its agent holds each app to the figure its project says (decision 0257).
    pub takes_memory: bool,
    /// What its team lets it take (decision 0024): an app is moved to it only while it takes the app's kind.
    pub labels: BTreeSet<ServerLabel>,
    /// Its processor's kind, as its agent said (decision 0094): no app goes from one kind to the other.
    pub arch: Option<Arch>,
    pub memory_total_mb: u64,
    pub memory_reserved_mb: u64,
    pub apps: u32,
    /// What its apps did lately; empty where nothing was told.
    pub load: ServerLoad,
}

impl PoolServer {
    /// Whether it is labelled for an app of this environment, as placing one asks.
    pub(crate) fn takes(&self, environment: EnvTarget) -> bool {
        self.labels.contains(&Need::for_environment(environment).label)
    }

    /// Whether what runs on `from` may go here as far as their processors go.
    pub(crate) fn runs_builds_of(&self, from: &Self) -> bool {
        !known_to_differ(self.arch, from.arch)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pool {
    pub servers: Vec<PoolServer>,
    /// Memory wanted by apps the scheduler could not place anywhere.
    pub waiting_mb: u64,
    /// The draining servers that some of those apps are counted for, since a new one would not hold them.
    pub waited_for: BTreeSet<ServerId>,
    /// The most servers it may have, which is not the number its team set as the account's limit.
    pub limit: PoolLimit,
    /// The productions' spreads on these servers, in every phase (decision 0178).
    pub spreads: Vec<Spread>,
    /// Who asked for each move of the team's that has not reached its new server yet: nothing is evened out meanwhile.
    pub under_way: Vec<MoveCause>,
    /// The apps whose newest deploy waits for more memory than the server they run on has for them (decision 1846). The
    /// autoscaler moves none of them, for that deploy would be handed what the app has.
    pub wait_for_memory: BTreeSet<(ProjectId, EnvTarget)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScalingPolicy {
    /// Scale out above this share of active memory reserved, in percent.
    pub high_watermark: u8,
    /// Consider scaling in below this, in percent.
    pub low_watermark: u8,
    /// Minimum time between scale-outs, moves and drains, so the pool does not flap.
    pub cooldown: Duration,
    /// Room kept free on some active server, so the next app lands on headroom rather than on a booting server:
    /// one production app's.
    pub spare_mb: u64,
    /// How many minutes in a row a server's load must stay high to count.
    pub sustained_minutes: u8,
    /// How many minutes of each server's load are weighed, and a trend is read from.
    pub trend_minutes: u8,
    /// How far ahead a trend is read, in minutes: about how long a new server takes to boot and take its first app.
    pub forecast_minutes: u8,
    /// Answers no faster than this, in microseconds, are slow.
    pub slow_us: u64,
    /// How much fuller one server must be than another before an app moves to even them out, in percentage points of
    /// their memory (decision 0246).
    pub apart_points: u8,
    /// How long an app that moved, or whose move was cancelled, is not moved to even servers out (decision 0246).
    pub rest: Duration,
}

impl Default for ScalingPolicy {
    fn default() -> Self {
        Self {
            high_watermark: 80,
            low_watermark: 30,
            cooldown: Duration::from_secs(300),
            spare_mb: PRODUCTION_MEMORY_MB,
            sustained_minutes: 3,
            trend_minutes: 15,
            forecast_minutes: 10,
            slow_us: 200_000,
            apart_points: 30,
            rest: Duration::from_secs(24 * 60 * 60),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scaling {
    Hold(HoldReason),
    ScaleOut,
    /// Stop placing apps on this server and move its apps off.
    Drain(ServerId),
    /// Put a draining server back to work instead of creating a new one.
    Undrain(ServerId),
    /// Destroy an empty, draining server that the edge has let go.
    Destroy(ServerId),
    /// Move one app off a busy server to a quiet one with room for it.
    Relieve {
        from: ServerId,
        to: ServerId,
        project: ProjectId,
        environment: EnvTarget,
    },
    /// Move one app off a full server to an emptier one, to even them out (decision 0246).
    Even {
        from: ServerId,
        to: ServerId,
        project: ProjectId,
        environment: EnvTarget,
    },
    /// Start a production's web processes on a quiet server besides its home and its other spreads (decision 0178).
    Spread {
        from: ServerId,
        to: ServerId,
        project: ProjectId,
    },
    /// End a production's spread on `server`: it stops at once while it starts, and leaves once it serves.
    EndSpread {
        project: ProjectId,
        server: ServerId,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldReason {
    Steady,
    CoolingDown,
    ServerBooting,
    /// An app is on its way to another server: what evens servers out, and whether anything is left to, waits for it.
    Moving,
    /// Under pressure at the limit: keep serving on what exists, alert, offer a one-click raise.
    AtMaxServers,
}

pub fn decide(
    policy: &ScalingPolicy,
    pool: &Pool,
    last_action: Option<Timestamp>,
    now: Timestamp,
) -> Scaling {
    let cooling = last_action.is_some_and(|at| now.since(at) < policy.cooldown);
    match scaling(policy, pool, cooling) {
        held @ Scaling::Hold(HoldReason::Steady | HoldReason::AtMaxServers) => {
            or_even(held, policy, pool, cooling)
        }
        decision => decision,
    }
}

/// What `decide` says before anything is evened out.
fn scaling(policy: &ScalingPolicy, pool: &Pool, cooling: bool) -> Scaling {
    // Only a server Weft made is its to destroy, or to put back to work: one the team connected and a person
    // drained stays as they left it.
    if let Some(empty) = pool.servers.iter().find(|s| s.state == PoolState::Draining && may_go(s)) {
        return Scaling::Destroy(empty.id.clone());
    }
    if pool.servers.iter().any(|s| s.state == PoolState::Provisioning) {
        return Scaling::Hold(HoldReason::ServerBooting);
    }
    let short = short_of_memory(policy, pool);
    let busy = busy_ones(policy, pool);
    // Every busy server is looked at: one that nothing here relieves may stay busy, and keeps no other from relief.
    if let Some(relief) = busy.iter().filter(|_| !short).find_map(|from| relief(policy, pool, from, true)) {
        return if cooling { Scaling::Hold(HoldReason::CoolingDown) } else { relief };
    }
    if short || !busy.is_empty() {
        if let Some(draining) = draining_to_keep(pool) {
            return Scaling::Undrain(draining.id.clone());
        }
        return if pool.limit.is_reached_by(pool_size(pool)) {
            Scaling::Hold(HoldReason::AtMaxServers)
        } else if cooling {
            Scaling::Hold(HoldReason::CoolingDown)
        } else if !short && busy.iter().all(|from| made_for_nothing(policy, pool, from)) {
            ending(policy, pool).unwrap_or(Scaling::Hold(HoldReason::Steady))
        } else {
            Scaling::ScaleOut
        };
    }
    if let Some(end) = ending(policy, pool) {
        return if cooling { Scaling::Hold(HoldReason::CoolingDown) } else { end };
    }
    let (reserved, total) = active_memory(pool, None);
    let cpu_low = cpu_within(policy, pool, None, policy.low_watermark);
    if above(reserved, total, policy.low_watermark) || active_count(pool) < 2 || !cpu_low {
        return Scaling::Hold(HoldReason::Steady);
    }
    if cooling {
        return Scaling::Hold(HoldReason::CoolingDown);
    }
    let Some(lightest) = lightest_active(pool) else { return Scaling::Hold(HoldReason::Steady) };
    let (_, total_without) = active_memory(pool, Some(&lightest.id));
    let spare_after = room_after(pool, lightest) >= policy.spare_mb;
    let cpu_after = cpu_within(policy, pool, Some(lightest), policy.high_watermark);
    if above(reserved, total_without, policy.high_watermark) || !spare_after || !cpu_after {
        return Scaling::Hold(HoldReason::Steady);
    }
    Scaling::Drain(lightest.id.clone())
}

/// Apps wait for a server, active servers' apps set aside more than the high watermark of their memory, or no active
/// server has the warm spare's room.
pub(crate) fn short_of_memory(policy: &ScalingPolicy, pool: &Pool) -> bool {
    let (reserved, total) = active_memory(pool, None);
    pool.waiting_mb > 0 || above(reserved, total, policy.high_watermark) || !has_spare(policy, pool)
}

/// Some active server has room for one more production app.
pub(crate) fn has_spare(policy: &ScalingPolicy, pool: &Pool) -> bool {
    pool.servers.iter().filter(|s| s.state == PoolState::Active).any(|s| free(s) >= policy.spare_mb)
}

pub(crate) fn free(server: &PoolServer) -> u64 {
    server.memory_total_mb.saturating_sub(server.memory_reserved_mb)
}

/// The most room an active server other than `leaving` would have left were all of `leaving`'s apps to land on it:
/// what a drain leaves for the warm spare, at worst.
fn room_after(pool: &Pool, leaving: &PoolServer) -> u64 {
    let others = pool.servers.iter().filter(|s| s.state == PoolState::Active && s.id != leaving.id);
    others.map(|s| free(s).saturating_sub(leaving.memory_reserved_mb)).max().unwrap_or(0)
}

/// The active servers' CPU over the last minutes, were `without` gone and its apps' CPU on the rest, stays within
/// `percent` of what the rest can give (with no `without`: of what they all can). True where some active server's CPU
/// is not known: memory alone decides then, as before decision 0093.
fn cpu_within(policy: &ScalingPolicy, pool: &Pool, without: Option<&PoolServer>, percent: u8) -> bool {
    let sustained = usize::from(policy.sustained_minutes.max(1));
    let active = pool.servers.iter().filter(|s| s.state == PoolState::Active);
    let known: Option<Vec<(&ServerId, (u64, u64))>> =
        active.map(|s| cpu_used(&s.load, sustained).map(|used| (&s.id, used))).collect();
    let Some(known) = known else { return true };
    let used = known.iter().fold(0_u64, |sum, (_, (used, _))| sum.saturating_add(*used));
    let leaving = without.map(|s| &s.id);
    let capacity = known
        .iter()
        .filter(|(id, _)| Some(*id) != leaving)
        .fold(0_u64, |sum, (_, (_, capacity))| sum.saturating_add(*capacity));
    !above(used, capacity, percent)
}

/// The re-check at apply time: is `decision` still allowed by the pool as it is now?
pub fn still_valid(decision: &Scaling, policy: &ScalingPolicy, pool: &Pool) -> bool {
    let state_of = |id: &ServerId| pool.servers.iter().find(|s| &s.id == id);
    match decision {
        Scaling::Hold(_) => true,
        Scaling::ScaleOut => !pool.limit.is_reached_by(pool_size(pool)),
        Scaling::Drain(id) => {
            state_of(id).is_some_and(|s| s.state == PoolState::Active && s.movable && !s.edge)
                && active_count(pool) > 1
        }
        Scaling::Undrain(id) => state_of(id).is_some_and(|s| s.state == PoolState::Draining && s.removable),
        Scaling::Destroy(id) => state_of(id).is_some_and(|s| s.state == PoolState::Draining && may_go(s)),
        Scaling::Relieve { from, to, project, environment } => {
            let home = state_of(from).filter(|s| s.state == PoolState::Active);
            let app = home.and_then(|s| {
                let mut apps = s.load.apps.iter();
                let app = apps.find(|a| &a.project == project && a.environment == *environment && a.movable);
                app.map(|app| (s, app))
            });
            from != to
                && app.is_some_and(|(home, app)| {
                    state_of(to).is_some_and(|s| {
                        s.state == PoolState::Active
                            && s.takes(*environment)
                            && s.runs_builds_of(home)
                            && s.room_for(app).is_some()
                    })
                })
        }
        Scaling::Even { from, to, project, environment } => {
            may_even(policy, pool, (from, to), (project, *environment))
        }
        Scaling::Spread { from, to, project } => may_spread(pool, from, to, project),
        Scaling::EndSpread { project, server } => may_end(&pool.spreads, project, server),
    }
}

/// Every server counts against the limit, booting and draining ones included.
fn pool_size(pool: &Pool) -> u32 {
    u32::try_from(pool.servers.len()).unwrap_or(u32::MAX)
}

fn active_count(pool: &Pool) -> usize {
    pool.servers.iter().filter(|s| s.state == PoolState::Active).count()
}

/// What active servers' apps set aside, and what they have; saturating, since a server whose agent cannot
/// tell its memory counts as very large.
pub(crate) fn active_memory(pool: &Pool, without: Option<&ServerId>) -> (u64, u64) {
    pool.servers.iter().filter(|s| s.state == PoolState::Active).fold((0, 0), |(reserved, total), s| {
        let counted = if Some(&s.id) == without { 0 } else { s.memory_total_mb };
        (reserved.saturating_add(s.memory_reserved_mb), total.saturating_add(counted))
    })
}

/// `part` is more than `percent` of `whole`. An empty whole is full: nothing fits in it.
pub(crate) fn above(part: u64, whole: u64, percent: u8) -> bool {
    u128::from(part) * 100 > u128::from(whole) * u128::from(percent)
}

/// Whether a draining server may be destroyed: only one Weft made, with no apps, that the edge does not keep.
const fn may_go(server: &PoolServer) -> bool {
    server.removable && server.apps == 0 && !server.edge
}

/// The draining server Weft made to put back to work: one that an app waits for before any other, then the lowest id.
fn draining_to_keep(pool: &Pool) -> Option<&PoolServer> {
    pool.servers
        .iter()
        .filter(|s| s.state == PoolState::Draining && s.removable)
        .min_by_key(|s| (!pool.waited_for.contains(&s.id), &s.id))
}

/// The active server Weft may remove, whose apps may move and which its team's edge does not name, that has the
/// least set aside on it.
fn lightest_active(pool: &Pool) -> Option<&PoolServer> {
    pool.servers
        .iter()
        .filter(|s| s.state == PoolState::Active && s.removable && s.movable && !s.edge)
        .min_by(|a, b| a.memory_reserved_mb.cmp(&b.memory_reserved_mb).then_with(|| a.id.cmp(&b.id)))
}

#[cfg(test)]
#[path = "autoscale_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "autoscale_kinds_tests.rs"]
mod kinds_tests;

#[cfg(test)]
#[path = "autoscale_signals_tests.rs"]
mod signals_tests;
