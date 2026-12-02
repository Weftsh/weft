//! Autoscaling the server pool (PRD, "Autoscaling"): servers, not replicas.
//!
//! The policy is a pure function of what the pool looks like now. Its decisions are applied later, possibly
//! by another control-plane instance, so every decision is re-checked against the pool at apply time with
//! `still_valid` (a compare-and-set in the store). `specs/tla/Autoscaler.tla` models two instances deciding
//! and applying at once, and breaks when the re-check is skipped.

use std::time::Duration;

use crate::ids::ServerId;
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
    pub memory_total_mb: u64,
    pub memory_reserved_mb: u64,
    pub apps: u32,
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
    /// Minimum time between scale-outs and drains, so the pool does not flap.
    pub cooldown: Duration,
}

impl Default for ScalingPolicy {
    fn default() -> Self {
        Self { high_watermark: 80, low_watermark: 30, cooldown: Duration::from_secs(300) }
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
    if let Some(empty) = pool.servers.iter().find(|s| s.state == PoolState::Draining && s.apps == 0) {
        return Scaling::Destroy(empty.id.clone());
    }
    if pool.servers.iter().any(|s| s.state == PoolState::Provisioning) {
        return Scaling::Hold(HoldReason::ServerBooting);
    }
    let cooling = last_action.is_some_and(|at| now.since(at) < policy.cooldown);
    let (reserved, total) = active_memory(pool, None);
    if pool.waiting_mb > 0 || above(reserved, total, policy.high_watermark) {
        if let Some(draining) = lowest_id(pool, PoolState::Draining) {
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
    if above(reserved, total, policy.low_watermark) || active_count(pool) < 2 {
        return Scaling::Hold(HoldReason::Steady);
    }
    if cooling {
        return Scaling::Hold(HoldReason::CoolingDown);
    }
    let Some(lightest) = lightest_active(pool) else { return Scaling::Hold(HoldReason::Steady) };
    let (_, total_without) = active_memory(pool, Some(&lightest.id));
    if above(reserved, total_without, policy.high_watermark) {
        return Scaling::Hold(HoldReason::Steady);
    }
    Scaling::Drain(lightest.id.clone())
}

/// The re-check at apply time: is `decision` still allowed by the pool as it is now?
pub fn still_valid(decision: &Scaling, pool: &Pool) -> bool {
    let state_of = |id: &ServerId| pool.servers.iter().find(|s| &s.id == id);
    match decision {
        Scaling::Hold(_) => true,
        Scaling::ScaleOut => pool_size(pool) < pool.max_servers,
        Scaling::Drain(id) => {
            state_of(id).is_some_and(|s| s.state == PoolState::Active) && active_count(pool) > 1
        }
        Scaling::Undrain(id) => state_of(id).is_some_and(|s| s.state == PoolState::Draining),
        Scaling::Destroy(id) => state_of(id).is_some_and(|s| s.state == PoolState::Draining && s.apps == 0),
    }
}

/// Every server counts against the limit, booting and draining ones included.
fn pool_size(pool: &Pool) -> u32 {
    u32::try_from(pool.servers.len()).unwrap_or(u32::MAX)
}

fn active_count(pool: &Pool) -> usize {
    pool.servers.iter().filter(|s| s.state == PoolState::Active).count()
}

fn active_memory(pool: &Pool, without: Option<&ServerId>) -> (u64, u64) {
    pool.servers.iter().filter(|s| s.state == PoolState::Active).fold((0, 0), |(reserved, total), s| {
        let counted = if Some(&s.id) == without { 0 } else { s.memory_total_mb };
        (reserved + s.memory_reserved_mb, total + counted)
    })
}

/// `part` is more than `percent` of `whole`. An empty whole is full: nothing fits in it.
fn above(part: u64, whole: u64, percent: u8) -> bool {
    u128::from(part) * 100 > u128::from(whole) * u128::from(percent)
}

fn lowest_id(pool: &Pool, state: PoolState) -> Option<&PoolServer> {
    pool.servers.iter().filter(|s| s.state == state).min_by(|a, b| a.id.cmp(&b.id))
}

fn lightest_active(pool: &Pool) -> Option<&PoolServer> {
    pool.servers
        .iter()
        .filter(|s| s.state == PoolState::Active)
        .min_by(|a, b| a.memory_reserved_mb.cmp(&b.memory_reserved_mb).then_with(|| a.id.cmp(&b.id)))
}

#[cfg(test)]
#[path = "autoscale_tests.rs"]
mod tests;
