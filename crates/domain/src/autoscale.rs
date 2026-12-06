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
//! server's app moves to a quiet server with room; with none, a server is added for it.

use std::time::Duration;

use crate::autoscale_load::{ServerLoad, busy, cpu_used, quiet};
use crate::env::EnvTarget;
use crate::ids::{ProjectId, ServerId};
use crate::placement::PRODUCTION_MEMORY_MB;
use crate::time::Timestamp;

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
    /// domain reaches it by this server's address, which only the domain's owner can point elsewhere.
    pub movable: bool,
    /// Named by its team's edge as the holder of the edge address or the one standing by (decision 0086): it is
    /// kept, since removing it would leave the address with one server, or none, until a look at the edge finds
    /// another.
    pub edge: bool,
    pub memory_total_mb: u64,
    pub memory_reserved_mb: u64,
    pub apps: u32,
    /// What its apps did lately; empty where nothing was told.
    pub load: ServerLoad,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pool {
    pub servers: Vec<PoolServer>,
    /// Memory wanted by apps the scheduler could not place anywhere.
    pub waiting_mb: u64,
    /// The one admin setting: the most servers Weft may run in the account.
    pub max_servers: u32,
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
    /// Destroy an empty, draining server.
    Destroy(ServerId),
    /// Move one app off a busy server to a quiet one with room for it.
    Relieve {
        from: ServerId,
        to: ServerId,
        project: ProjectId,
        environment: EnvTarget,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldReason {
    Steady,
    CoolingDown,
    ServerBooting,
    /// Under pressure at the limit: keep serving on what exists, alert, offer a one-click raise.
    AtMaxServers,
}

pub fn decide(
    policy: &ScalingPolicy,
    pool: &Pool,
    last_action: Option<Timestamp>,
    now: Timestamp,
) -> Scaling {
    // Only a server Weft made is its to destroy, or to put back to work: one the team connected and a person
    // drained stays as they left it.
    if let Some(empty) =
        pool.servers.iter().find(|s| s.state == PoolState::Draining && s.apps == 0 && s.removable)
    {
        return Scaling::Destroy(empty.id.clone());
    }
    if pool.servers.iter().any(|s| s.state == PoolState::Provisioning) {
        return Scaling::Hold(HoldReason::ServerBooting);
    }
    let cooling = last_action.is_some_and(|at| now.since(at) < policy.cooldown);
    let short = short_of_memory(policy, pool);
    let busy = pool.servers.iter().find(|s| busy(s, policy).is_some());
    if let Some(relief) = busy.filter(|_| !short).and_then(|from| relief(policy, pool, from)) {
        return if cooling { Scaling::Hold(HoldReason::CoolingDown) } else { relief };
    }
    if short || busy.is_some() {
        if let Some(draining) = lowest_draining(pool) {
            return Scaling::Undrain(draining.id.clone());
        }
        return if pool_size(pool) >= pool.max_servers {
            Scaling::Hold(HoldReason::AtMaxServers)
        } else if cooling {
            Scaling::Hold(HoldReason::CoolingDown)
        } else {
            Scaling::ScaleOut
        };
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

fn free(server: &PoolServer) -> u64 {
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

/// The move that relieves busy `from`: its busiest app that may move (the one answering slower first, if that is why),
/// to the quiet active server with the most room that has room for it.
fn relief(policy: &ScalingPolicy, pool: &Pool, from: &PoolServer) -> Option<Scaling> {
    let mut apps: Vec<(usize, &crate::autoscale_load::AppLoad)> =
        from.load.apps.iter().enumerate().filter(|(_, a)| a.movable).collect();
    let slow = match busy(from, policy) {
        Some(crate::autoscale_load::Busy::Slower { app, .. }) => Some(app),
        _ => None,
    };
    apps.sort_by(|(i, a), (j, b)| {
        (Some(*j) == slow)
            .cmp(&(Some(*i) == slow))
            .then_with(|| b.cpu_ms.cmp(&a.cpu_ms))
            .then_with(|| a.project.cmp(&b.project))
    });
    let mut quiet_ones: Vec<&PoolServer> =
        pool.servers.iter().filter(|s| s.id != from.id && quiet(s, policy)).collect();
    quiet_ones.sort_by(|a, b| free(b).cmp(&free(a)).then_with(|| a.id.cmp(&b.id)));
    apps.iter().find_map(|(_, app)| {
        let to = quiet_ones.iter().find(|s| free(s) >= app.memory_mb)?;
        Some(Scaling::Relieve {
            from: from.id.clone(),
            to: to.id.clone(),
            project: app.project.clone(),
            environment: app.environment,
        })
    })
}

/// The re-check at apply time: is `decision` still allowed by the pool as it is now?
pub fn still_valid(decision: &Scaling, pool: &Pool) -> bool {
    let state_of = |id: &ServerId| pool.servers.iter().find(|s| &s.id == id);
    match decision {
        Scaling::Hold(_) => true,
        Scaling::ScaleOut => pool_size(pool) < pool.max_servers,
        Scaling::Drain(id) => {
            state_of(id).is_some_and(|s| s.state == PoolState::Active && s.movable && !s.edge)
                && active_count(pool) > 1
        }
        Scaling::Undrain(id) => state_of(id).is_some_and(|s| s.state == PoolState::Draining && s.removable),
        Scaling::Destroy(id) => {
            state_of(id).is_some_and(|s| s.state == PoolState::Draining && s.apps == 0 && s.removable)
        }
        Scaling::Relieve { from, to, project, environment } => {
            let app = state_of(from).filter(|s| s.state == PoolState::Active).and_then(|s| {
                s.load
                    .apps
                    .iter()
                    .find(|a| &a.project == project && a.environment == *environment && a.movable)
            });
            from != to
                && app.is_some_and(|app| {
                    state_of(to).is_some_and(|s| s.state == PoolState::Active && free(s) >= app.memory_mb)
                })
        }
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

/// The draining server Weft made with the lowest id.
fn lowest_draining(pool: &Pool) -> Option<&PoolServer> {
    pool.servers
        .iter()
        .filter(|s| s.state == PoolState::Draining && s.removable)
        .min_by(|a, b| a.id.cmp(&b.id))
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
#[path = "autoscale_signals_tests.rs"]
mod signals_tests;
