//! What evens a full and an almost empty server out (decision 0246): one app moves from the fullest server to the
//! emptiest while they are far apart, as `Autoscaler.tla` has it (`MayEven`).
//!
//! A server is as full as the share of its memory that is set aside, booked moves and spreads counted with it. An app
//! never moves where its new server would then be the fuller of the two, which is what ends the moves, nor where the last
//! room for one more production app would go (decision 0093).
//!
//! What the pool does not hold is for who looks at it to ask of the app that is named: whether it has rested, and whether
//! another server could get its build. One that may not go is given back as passed over, and the next is named.

use std::cmp::Ordering;

use crate::autoscale::{HoldReason, Pool, PoolServer, PoolState, Scaling, ScalingPolicy, free};
use crate::autoscale_load::{AppLoad, PassedOver, quiet};
use crate::autoscale_spread::runs;
use crate::env::EnvTarget;
use crate::ids::{ProjectId, ServerId};
use crate::moves::MoveCause;
use crate::placement::UNKNOWN_MEMORY_MB;
use crate::time::Timestamp;

/// The move that evens two servers out, or `None` where there is none. The fullest server and the emptiest come first,
/// then the next two far enough apart, the fullest first. Of the apps that may go, it is the one asked least, then the one
/// with the most memory set aside, then the lowest id.
pub fn evening_out(policy: &ScalingPolicy, pool: &Pool) -> Option<Scaling> {
    let mut fullest: Vec<&PoolServer> = pool.servers.iter().filter(|s| counts(s)).collect();
    let mut emptiest = fullest.clone();
    fullest.sort_by(|a, b| by_fullness(b, a).then_with(|| a.id.cmp(&b.id)));
    emptiest.sort_by(|a, b| by_fullness(a, b).then_with(|| a.id.cmp(&b.id)));
    fullest.iter().find_map(|from| {
        emptiest.iter().find_map(|to| {
            let apps = from.load.apps.iter().filter(|app| evens(policy, pool, (from, to), app));
            let app = apps.min_by(|a, b| {
                (asked(a).cmp(&asked(b)))
                    .then_with(|| b.memory_mb.cmp(&a.memory_mb))
                    .then_with(|| (&a.project, a.environment).cmp(&(&b.project, b.environment)))
            })?;
            Some(Scaling::Even {
                from: from.id.clone(),
                to: to.id.clone(),
                project: app.project.clone(),
                environment: app.environment,
            })
        })
    })
}

/// `held`, or the move that evens servers out in its place. While there is one to make, nothing is held at the limit: it
/// waits for the cooldown, and for every move of the team that is on its way. One the autoscaler began may yet make the
/// room that is short, so nothing is held for want of it before it is there either.
pub(crate) fn or_even(held: Scaling, policy: &ScalingPolicy, pool: &Pool, cooling: bool) -> Scaling {
    let next = evening_out(policy, pool);
    if pool.under_way.contains(&MoveCause::Autoscaler) || (next.is_some() && !pool.under_way.is_empty()) {
        return Scaling::Hold(HoldReason::Moving);
    }
    match next {
        Some(_) if cooling => Scaling::Hold(HoldReason::CoolingDown),
        Some(even) => even,
        None => held,
    }
}

/// What such a move was decided on, for the store to hold against what it has as it books it: while they are the same, the
/// rule still allows the move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvenSeen {
    /// Every active server of the pool.
    pub servers: Vec<ServerSeen>,
    /// The app rests if its newest move changed after this.
    pub rested_since: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerSeen {
    pub id: ServerId,
    /// `None` where its agent has not said it.
    pub memory_total_mb: Option<u64>,
    /// What its apps, the moves booked to it and its spreads set aside.
    pub memory_reserved_mb: u64,
    pub takes_productions: bool,
}

impl EvenSeen {
    pub fn of(policy: &ScalingPolicy, pool: &Pool, now: Timestamp) -> Self {
        let active = pool.servers.iter().filter(|s| s.state == PoolState::Active);
        let seen = |s: &PoolServer| ServerSeen {
            id: s.id.clone(),
            memory_total_mb: (s.memory_total_mb != UNKNOWN_MEMORY_MB).then_some(s.memory_total_mb),
            memory_reserved_mb: s.memory_reserved_mb,
            takes_productions: s.takes(EnvTarget::Production),
        };
        Self { servers: active.map(seen).collect(), rested_since: now.minus(policy.rest) }
    }
}

/// The re-check of such a move at apply time: all of the rule but which app and which servers come first.
pub(crate) fn may_even(
    policy: &ScalingPolicy,
    pool: &Pool,
    (from, to): (&ServerId, &ServerId),
    (project, environment): (&ProjectId, EnvTarget),
) -> bool {
    let server = |id: &ServerId| pool.servers.iter().find(|s| &s.id == id && counts(s));
    server(from).zip(server(to)).is_some_and(|(from, to)| {
        let mut apps = from.load.apps.iter();
        apps.any(|app| {
            &app.project == project && app.environment == environment && evens(policy, pool, (from, to), app)
        })
    })
}

/// Whether `app` moving off `from` evens it and `to` out.
fn evens(policy: &ScalingPolicy, pool: &Pool, (from, to): (&PoolServer, &PoolServer), app: &AppLoad) -> bool {
    apart(policy, from, to) && kept_by(policy, pool, (from, to), app).is_none()
}

/// What keeps an app from going to an emptier server (`crate::stays` says it in words).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeptBy {
    /// It is a spread, or a production with one there, or sets nothing aside: nothing a person would change.
    Itself,
    /// A custom domain that reaches it by its server's address.
    Domain,
    /// The labels of the server it would go to.
    Labels,
    Processors,
    /// It has no room there, would make that server the fuller one, or would take the warm spare's room.
    Size,
    /// The server it would go to is not quiet.
    AtWork,
    PassedOver(PassedOver),
    /// It runs on its new server, and the one it left still forwards to it.
    Moving,
}

/// The first thing that keeps `app` on `from` rather than on `to`, however full the two are; `None` where it may go.
pub(crate) fn kept_by(
    policy: &ScalingPolicy,
    pool: &Pool,
    (from, to): (&PoolServer, &PoolServer),
    app: &AppLoad,
) -> Option<KeptBy> {
    let spread_there = app.environment == EnvTarget::Production && runs(pool, &app.project, &to.id);
    // One that sets nothing aside evens nothing out, and fits anywhere, also on a server past its memory.
    if app.memory_mb == 0 || app.spread || spread_there {
        Some(KeptBy::Itself)
    } else if app.pinned_by.is_some() {
        Some(KeptBy::Domain)
    } else if !to.takes(app.environment) {
        Some(KeptBy::Labels)
    } else if !to.runs_builds_of(from) {
        Some(KeptBy::Processors)
    } else if !small_enough(policy, pool, (from, to), app) {
        Some(KeptBy::Size)
    } else if !quiet(to, policy) {
        Some(KeptBy::AtWork)
    } else if let Some(why) = app.passed_over {
        Some(KeptBy::PassedOver(why))
    } else {
        (!app.movable).then_some(KeptBy::Moving)
    }
}

/// Whether `to` has room for what `app` needs there, would not be the fuller of the two with it, and leaves the warm
/// spare its room.
pub(crate) fn small_enough(
    policy: &ScalingPolicy,
    pool: &Pool,
    (from, to): (&PoolServer, &PoolServer),
    app: &AppLoad,
) -> bool {
    to.room_for(app).is_some_and(|there| {
        let moved = (app.memory_mb, there);
        not_too_far((from, to), moved) && keeps_spare(policy, pool, (from, to), moved)
    })
}

/// The emptiest server and those far enough from it for an app to go there, where there are any.
pub(crate) fn far_apart<'a>(
    policy: &ScalingPolicy,
    pool: &'a Pool,
) -> Option<(&'a PoolServer, Vec<&'a PoolServer>)> {
    let weighed = || pool.servers.iter().filter(|s| counts(s));
    let emptiest = weighed().min_by(|a, b| by_fullness(a, b).then_with(|| a.id.cmp(&b.id)))?;
    let fuller: Vec<&PoolServer> = weighed().filter(|s| apart(policy, s, emptiest)).collect();
    (!fuller.is_empty()).then_some((emptiest, fuller))
}

/// Whether its fullness is weighed: an active server whose agent can tell its memory.
fn counts(server: &PoolServer) -> bool {
    server.state == PoolState::Active && (1..UNKNOWN_MEMORY_MB).contains(&server.memory_total_mb)
}

/// `part` of the one server's memory against the whole of the other's, to compare shares without dividing.
fn times(part: u64, whole: u64) -> u128 {
    u128::from(part) * u128::from(whole)
}

fn by_fullness(a: &PoolServer, b: &PoolServer) -> Ordering {
    times(a.memory_reserved_mb, b.memory_total_mb).cmp(&times(b.memory_reserved_mb, a.memory_total_mb))
}

/// `from` is fuller than `to` by at least the policy's percentage points.
fn apart(policy: &ScalingPolicy, from: &PoolServer, to: &PoolServer) -> bool {
    let full = times(from.memory_reserved_mb, to.memory_total_mb).saturating_mul(100);
    let empty = times(to.memory_reserved_mb, from.memory_total_mb).saturating_mul(100);
    let points = times(from.memory_total_mb, to.memory_total_mb).saturating_mul(policy.apart_points.into());
    from.id != to.id && full >= empty.saturating_add(points)
}

/// With `off` less on `from` and `onto` more on `to`, `to` is not the fuller.
fn not_too_far((from, to): (&PoolServer, &PoolServer), (off, onto): (u64, u64)) -> bool {
    from.memory_reserved_mb.checked_sub(off).is_some_and(|left| {
        let there = to.memory_reserved_mb.saturating_add(onto);
        times(there, from.memory_total_mb) <= times(left, to.memory_total_mb)
    })
}

/// If some active server has room for one more production app, one has it still with `off` gone from `from` and `onto`
/// more on `to`: of all of them, as adding a server asks (`has_spare`), and of those that take productions, where one
/// could be placed.
fn keeps_spare(
    policy: &ScalingPolicy,
    pool: &Pool,
    (from, to): (&PoolServer, &PoolServer),
    (off, onto): (u64, u64),
) -> bool {
    let after = |s: &PoolServer| {
        if s.id == to.id {
            free(s).saturating_sub(onto)
        } else if s.id == from.id {
            s.memory_total_mb.saturating_sub(s.memory_reserved_mb.saturating_sub(off))
        } else {
            free(s)
        }
    };
    let kept = |counted: fn(&PoolServer) -> bool| {
        let active = || pool.servers.iter().filter(|s| s.state == PoolState::Active && counted(s));
        !active().any(|s| free(s) >= policy.spare_mb) || active().any(|s| after(s) >= policy.spare_mb)
    };
    kept(|_| true) && kept(|s| s.takes(EnvTarget::Production))
}

/// Its requests over all the minutes the autoscaler reads.
fn asked(app: &AppLoad) -> u64 {
    app.requests.iter().fold(0, |sum, requests| sum.saturating_add(*requests))
}

#[cfg(test)]
#[path = "autoscale_even_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "autoscale_even_model_tests.rs"]
mod model_tests;

#[cfg(test)]
#[path = "autoscale_even_decide_tests.rs"]
mod decide_tests;
