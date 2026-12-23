//! What evens a full and an almost empty server out (decision 0246): one app moves from the fullest server to the
//! emptiest while they are far apart, as `Autoscaler.tla` has it (`MayEven`).
//!
//! A server is as full as the share of its memory that is set aside, booked moves and spreads counted with it. An app
//! never moves where its new server would then be the fuller of the two, which is what ends the moves, nor where the last
//! room for one more production app would go (decision 0093).
//!
//! What the pool does not hold is for who looks at it to ask: that no other move of the team is under way, and that the
//! app has rested. One that has not is given as one that may not move.

use std::cmp::Ordering;

use crate::autoscale::{Pool, PoolServer, PoolState, Scaling, ScalingPolicy, free};
use crate::autoscale_load::{AppLoad, quiet};
use crate::autoscale_spread::runs;
use crate::env::EnvTarget;
use crate::ids::{ProjectId, ServerId};
use crate::placement::UNKNOWN_MEMORY_MB;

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
    let spread_there = app.environment == EnvTarget::Production && runs(pool, &app.project, &to.id);
    // One that sets nothing aside evens nothing out, and fits anywhere, also on a server past its memory.
    app.memory_mb > 0
        && app.movable
        && !app.spread
        && apart(policy, from, to)
        && to.takes(app.environment)
        && to.runs_builds_of(from)
        && free(to) >= app.memory_mb
        && !spread_there
        && quiet(to, policy)
        && not_too_far(from, to, app.memory_mb)
        && keeps_spare(policy, pool, (from, to), app.memory_mb)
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

/// With `moved` more on `to` and as much less on `from`, `to` is not the fuller.
fn not_too_far(from: &PoolServer, to: &PoolServer, moved: u64) -> bool {
    from.memory_reserved_mb.checked_sub(moved).is_some_and(|left| {
        let there = to.memory_reserved_mb.saturating_add(moved);
        times(there, from.memory_total_mb) <= times(left, to.memory_total_mb)
    })
}

/// If some active server has room for one more production app, one has it still with `moved` gone from `from` to `to`:
/// of all of them, as adding a server asks (`has_spare`), and of those that take productions, where one could be placed.
fn keeps_spare(
    policy: &ScalingPolicy,
    pool: &Pool,
    (from, to): (&PoolServer, &PoolServer),
    moved: u64,
) -> bool {
    let after = |s: &PoolServer| {
        if s.id == to.id {
            free(s).saturating_sub(moved)
        } else if s.id == from.id {
            s.memory_total_mb.saturating_sub(s.memory_reserved_mb.saturating_sub(moved))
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
mod tests;

#[cfg(test)]
#[path = "autoscale_even_model_tests.rs"]
mod model_tests;
