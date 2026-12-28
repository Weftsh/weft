//! What a server's apps did lately, as the autoscaler weighs it (decision 0093): the CPU its apps used, as a share of
//! its processors, and for each app placed on it, its requests and how long its answers took, minute by minute. An
//! app's own minutes follow it wherever it ran, so an app that moved, or was deployed again, is one line, and a server
//! that took an app does not read as a surge.
//!
//! A server is busy when its apps' load stays high for `sustained_minutes` in a row, or when the rate its apps'
//! requests are rising at would take its CPU past the high watermark within `forecast_minutes`. Only a server that
//! something would relieve counts: one whose agent takes spreads running a production that may spread to another
//! server (decision 0178), or two or more apps, one of which may move. One preview, or one private production, that
//! fills its server is its replicas' work there, and adding a server would not help it; nor would it help a production
//! on a server whose agent is from before spreads, since a server added for it would run the same release or one later,
//! but nothing could be spread from it.

use crate::autoscale::{PoolServer, PoolState, ScalingPolicy};
use crate::env::EnvTarget;
use crate::ids::ProjectId;

/// A minute of a server's time, in milliseconds of CPU: the most one processor can give.
const MINUTE_MS: u64 = 60_000;

/// What the apps on one server did over the last `trend_minutes`, a minute each, oldest first, ending with the last
/// whole minute.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerLoad {
    /// Its processors, as its agent last said; `None` from an agent that cannot tell, whose CPU is then not weighed.
    pub cpus: Option<u32>,
    /// The CPU time apps used on it each minute, in milliseconds, whichever apps they were; `None` for a minute no
    /// app's use was told.
    pub cpu_ms: Vec<Option<u64>>,
    /// The apps placed on it now.
    pub apps: Vec<AppLoad>,
}

/// One app placed on a server, over the same minutes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppLoad {
    pub project: ProjectId,
    pub environment: EnvTarget,
    /// The app as people call it ("shop's production"), for the activity log.
    pub name: String,
    /// What it sets aside on the server.
    pub memory_mb: u64,
    /// Whether it may move: not a production a custom domain reaches by this server's address, nor an app with its only
    /// build here (decision 0071), or with a deploy that waits for memory (decision 1846).
    pub movable: bool,
    /// The custom domain that reaches it by this server's address, where one does: the first by name.
    pub pinned_by: Option<String>,
    /// It may not move to even servers out now, and why (decision 0246): but for `Folder` and `WaitsForMemory`, that
    /// alone, so a busy server may still give it up.
    pub passed_over: Option<PassedOver>,
    /// Whether it may spread to another server (decision 0178): only ever a production anyone may reach, whose build
    /// another server can get, not moving.
    pub may_spread: bool,
    /// Whether it runs here as a spread of a production whose home is another server: it never moves, and counts as
    /// one of the server's apps.
    pub spread: bool,
    /// Its requests each minute, wherever it ran.
    pub requests: Vec<u64>,
    /// How long 95 in 100 of its answers took each minute, in microseconds, wherever it ran.
    pub p95_us: Vec<u64>,
    /// The CPU time it used on this server over the last `sustained_minutes`, in milliseconds.
    pub cpu_ms: u64,
}

/// Why an app that was asked may not move to even servers out now (decision 0246).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassedOver {
    /// It moved within the policy's rest.
    Moved,
    /// A move of it was cancelled within the policy's rest.
    Cancelled,
    /// It has its only build where it runs (`only_build_here`): no server ever takes it, for this or anything else. Never
    /// one whose build the team's bucket may yet get: a person is told what to do about this one.
    Folder,
    /// Its newest deploy waits for more memory than its server has for it (`Pool::wait_for_memory`): nothing but that
    /// deploy's own move takes it.
    WaitsForMemory,
}

impl AppLoad {
    /// Whether it may spread to another server: a production that may (decision 0178).
    pub fn spreads(&self) -> bool {
        self.may_spread && self.environment == EnvTarget::Production
    }
}

/// Why a server is busy, with the figures that say so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Busy {
    /// Its apps used more than the high watermark of its processors in each of the last minutes: each minute's share,
    /// in percent, oldest first.
    Cpu { percents: Vec<u64>, cpus: u32 },
    /// One app answered slower as it was asked more, in each of the last minutes: its slowest minute's p95 and its
    /// quietest minute's requests among them, against the medians of the minutes before.
    Slower { app: usize, p95_us: u64, before_us: u64, requests: u64, before: u64 },
    /// At the rate its apps' requests are rising, their CPU would pass the high watermark within the forecast.
    Rising { now: u64, then: u64, cpus: u32 },
}

/// Whether `server` is busy, and why: only an active server whose agent takes spreads running a production that may
/// spread, or one running two or more apps, one of which may move.
pub fn busy(server: &PoolServer, policy: &ScalingPolicy) -> Option<Busy> {
    let load = &server.load;
    let moves = load.apps.len() >= 2 && load.apps.iter().any(|a| a.movable);
    let spreads = server.takes_spreads && load.apps.iter().any(AppLoad::spreads);
    if server.state != PoolState::Active || !(moves || spreads) {
        return None;
    }
    let sustained = usize::from(policy.sustained_minutes.max(1));
    if let Some((percents, cpus)) = cpu_percents(load, sustained)
        && percents.iter().all(|p| *p > u64::from(policy.high_watermark))
    {
        return Some(Busy::Cpu { percents, cpus });
    }
    if let Some(slower) = load.apps.iter().enumerate().find_map(|(i, app)| slower(i, app, policy)) {
        return Some(slower);
    }
    let (now, cpus) = cpu_percents(load, sustained).map(|(p, cpus)| (mean(&p), cpus))?;
    let then = forecast_percent(load, cpus, policy)?;
    (then > u64::from(policy.high_watermark) && then > now).then_some(Busy::Rising { now, then, cpus })
}

/// Whether `server` could take an app from a busy one: active, and running no app, or whose apps used no more than
/// the low watermark of its processors in each of the last minutes.
pub fn quiet(server: &PoolServer, policy: &ScalingPolicy) -> bool {
    if server.state != PoolState::Active {
        return false;
    }
    if server.apps == 0 && server.load.apps.is_empty() {
        return true;
    }
    let sustained = usize::from(policy.sustained_minutes.max(1));
    cpu_percents(&server.load, sustained)
        .is_some_and(|(percents, _)| percents.iter().all(|p| *p <= u64::from(policy.low_watermark)))
        && busy(server, policy).is_none()
}

/// Each of the last `sustained` minutes' CPU as a share of the server's processors, in percent: `None` unless its
/// processors and every one of those minutes are known.
pub(crate) fn cpu_percents(load: &ServerLoad, sustained: usize) -> Option<(Vec<u64>, u32)> {
    let cpus = load.cpus.filter(|cpus| *cpus > 0)?;
    let last = load.cpu_ms.get(load.cpu_ms.len().checked_sub(sustained)?..)?;
    let capacity = u64::from(cpus).saturating_mul(MINUTE_MS);
    let percents: Option<Vec<u64>> =
        last.iter().map(|ms| ms.map(|ms| ms.saturating_mul(100) / capacity)).collect();
    percents.map(|percents| (percents, cpus))
}

/// The CPU used over the last `sustained` minutes, in milliseconds, and what the server could give in them: `None`
/// unless known, as for `cpu_percents`.
pub(crate) fn cpu_used(load: &ServerLoad, sustained: usize) -> Option<(u64, u64)> {
    let cpus = load.cpus.filter(|cpus| *cpus > 0)?;
    let last = load.cpu_ms.get(load.cpu_ms.len().checked_sub(sustained)?..)?;
    let used = last.iter().try_fold(0_u64, |sum, ms| ms.map(|ms| sum.saturating_add(ms)))?;
    let minutes = u64::try_from(sustained).unwrap_or(u64::MAX);
    Some((used, u64::from(cpus).saturating_mul(MINUTE_MS).saturating_mul(minutes)))
}

fn mean(values: &[u64]) -> u64 {
    let count = u64::try_from(values.len()).unwrap_or(u64::MAX).max(1);
    values.iter().fold(0_u64, |sum, v| sum.saturating_add(*v)) / count
}

fn median(mut values: Vec<u64>) -> u64 {
    values.sort_unstable();
    values.get(values.len() / 2).copied().unwrap_or(0)
}

/// `app` answered slower as it was asked more: in each of the last `sustained` minutes, at least twice as slow as the
/// median of the minutes before (and no faster than `slow_us`), while asked at least half as often again.
fn slower(index: usize, app: &AppLoad, policy: &ScalingPolicy) -> Option<Busy> {
    let sustained = usize::from(policy.sustained_minutes.max(1));
    let split = app.requests.len().checked_sub(sustained)?;
    if app.p95_us.len() != app.requests.len() {
        return None;
    }
    let earlier = app.requests.get(..split)?.iter().zip(app.p95_us.get(..split)?);
    let (before, before_us): (Vec<u64>, Vec<u64>) = earlier.filter(|(requests, _)| **requests > 0).unzip();
    if before.len() < sustained {
        return None;
    }
    let (before, before_us) = (median(before), median(before_us));
    let last: Vec<(u64, u64)> =
        app.requests.get(split..)?.iter().copied().zip(app.p95_us.get(split..)?.iter().copied()).collect();
    let slow = before_us.saturating_mul(2).max(policy.slow_us);
    let held = last
        .iter()
        .all(|(requests, p95)| *p95 >= slow && requests.saturating_mul(2) >= before.saturating_mul(3));
    let p95_us = last.iter().map(|(_, p95)| *p95).max()?;
    let requests = last.iter().map(|(requests, _)| *requests).min()?;
    (held && requests > 0).then_some(Busy::Slower { app: index, p95_us, before_us, requests, before })
}

/// The server's CPU as a share of its processors `forecast_minutes` from now, in percent, were each app's CPU to
/// follow its requests: each app's use over the last minutes, times how far its requests' trend says they will have
/// risen by then. `None` unless every app's use there is known.
fn forecast_percent(load: &ServerLoad, cpus: u32, policy: &ScalingPolicy) -> Option<u64> {
    let sustained = usize::from(policy.sustained_minutes.max(1));
    cpu_used(load, sustained)?;
    let then = load.apps.iter().fold(0_u128, |sum, app| {
        let (num, den) = growth(&app.requests, sustained, u64::from(policy.forecast_minutes));
        sum.saturating_add(u128::from(app.cpu_ms).saturating_mul(num) / den.max(1))
    });
    let capacity = u128::from(cpus)
        .saturating_mul(u128::from(MINUTE_MS))
        .saturating_mul(u128::try_from(sustained).unwrap_or(u128::MAX));
    u64::try_from(then.saturating_mul(100) / capacity.max(1)).ok()
}

/// How many times its requests now (the mean of the last `sustained` minutes) a line through them says there will be
/// `ahead` minutes after the last, as a fraction no less than one. The smaller of the lines through every minute and
/// through the later half, so a step that has levelled off is not read as a climb; one, unless the app was asked
/// something in every minute.
pub(crate) fn growth(requests: &[u64], sustained: usize, ahead: u64) -> (u128, u128) {
    const ONE: (u128, u128) = (1, 1);
    if requests.len() < sustained.saturating_mul(2) || requests.contains(&0) {
        return ONE;
    }
    let Some(last) = requests.get(requests.len() - sustained..) else { return ONE };
    let now_sum = last.iter().map(|r| u128::from(*r)).sum::<u128>();
    let whole = ahead_of(requests, ahead);
    let half = requests.get(requests.len() / 2..).and_then(|later| ahead_of(later, ahead));
    let (Some(whole), Some(half)) = (whole, half) else { return ONE };
    // `ahead / now` for each line, with now = now_sum / sustained.
    let n = u128::try_from(sustained).unwrap_or(1);
    let ratio = |(num, den): (u128, u128)| (num.saturating_mul(n), den.saturating_mul(now_sum));
    let (a, b) = (ratio(whole), ratio(half));
    let smaller = if a.0.saturating_mul(b.1) <= b.0.saturating_mul(a.1) { a } else { b };
    if smaller.0 <= smaller.1 { ONE } else { smaller }
}

/// The least-squares line through `values` (at 0, 1, …), read `ahead` after the last, as a fraction; `None` unless it
/// climbs.
fn ahead_of(values: &[u64], ahead: u64) -> Option<(u128, u128)> {
    let m = i128::try_from(values.len()).ok().filter(|m| *m >= 2)?;
    let (sx, sxx) = (m * (m - 1) / 2, (m - 1) * m * (2 * m - 1) / 6);
    let (sy, sxy) = values.iter().zip(0_i128..).fold((0_i128, 0_i128), |(sy, sxy), (y, x)| {
        let y = i128::from(*y);
        (sy.saturating_add(y), sxy.saturating_add(x.saturating_mul(y)))
    });
    let den = m * sxx - sx * sx;
    let slope = m.saturating_mul(sxy).saturating_sub(sx.saturating_mul(sy));
    if slope <= 0 || den <= 0 {
        return None;
    }
    let at = (m - 1).saturating_add(i128::from(ahead));
    let num = sy.saturating_mul(den).saturating_add(slope.saturating_mul(m.saturating_mul(at) - sx));
    Some((u128::try_from(num).ok()?, u128::try_from(m * den).ok()?))
}

#[cfg(test)]
#[path = "autoscale_load_tests.rs"]
pub(crate) mod tests;
