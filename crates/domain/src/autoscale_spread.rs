//! What relieves a busy server, and when a production's spread ends (decisions 0093 and 0178).
//!
//! A busy server's busiest app is relieved first: the one answering slower, if that is why, then the one using the most
//! CPU. A production anyone may reach spreads from a server whose agent takes spreads: its web processes start on a
//! quiet server that takes spreads too, has room for them and runs no part of the app. Any other app moves, as decision 0093 had it, where it may and where its
//! server runs another app, since moving a server's only app relieves nothing; so does a production no server can take
//! a spread of. An app moves only to a server labelled for it, as a new app is placed (decision 0024), and moves and
//! spreads only where it gets no less memory than it has (decision 0257).
//! The newest spread of a production ends once every server running it has been quiet for the policy's sustained window
//! and its requests are not forecast to rise.

use crate::autoscale::{HoldReason, Pool, PoolServer, PoolState, Scaling, ScalingPolicy, free};
use crate::autoscale_load::{AppLoad, Busy, busy, growth, quiet};
use crate::env::EnvTarget;
use crate::ids::{ProjectId, ServerId};
use crate::placement::Need;
use crate::spreads::{Spread, SpreadPhase};
use crate::time::Timestamp;

#[path = "autoscale_hangs.rs"]
mod hangs;

pub use hangs::hangs_on;

impl PoolServer {
    /// What `app` would set aside here, moved or spread by the autoscaler: `None` where there is no room for it, or
    /// where the agent would give it less than it has.
    pub(crate) fn room_for(&self, app: &AppLoad) -> Option<u64> {
        need(app).never_less(self.takes_memory).filter(|needed| free(self) >= *needed)
    }
}

fn need(app: &AppLoad) -> Need {
    Need::running_with(app.environment, app.memory_mb)
}

/// The busy servers, in the pool's order.
pub(crate) fn busy_ones<'a>(policy: &ScalingPolicy, pool: &'a Pool) -> Vec<&'a PoolServer> {
    pool.servers.iter().filter(|s| busy(s, policy).is_some()).collect()
}

/// What relieves busy `from`: a spread of its busiest production that may spread, or a move of its busiest app that
/// may move; with `moves` false, only a spread.
pub(crate) fn relief(policy: &ScalingPolicy, pool: &Pool, from: &PoolServer, moves: bool) -> Option<Scaling> {
    let slow = match busy(from, policy) {
        Some(Busy::Slower { app, .. }) => Some(app),
        _ => None,
    };
    let others = from.load.apps.len() >= 2;
    let mut apps: Vec<(usize, &AppLoad)> = from
        .load
        .apps
        .iter()
        .enumerate()
        .filter(|(_, a)| a.spreads() || (moves && others && a.movable))
        .collect();
    apps.sort_by(|(i, a), (j, b)| {
        (Some(*j) == slow)
            .cmp(&(Some(*i) == slow))
            .then_with(|| b.cpu_ms.cmp(&a.cpu_ms))
            .then_with(|| a.project.cmp(&b.project))
    });
    let mut quiet_ones: Vec<&PoolServer> = pool
        .servers
        .iter()
        .filter(|s| s.id != from.id && quiet(s, policy) && s.runs_builds_of(from))
        .collect();
    quiet_ones.sort_by(|a, b| free(b).cmp(&free(a)).then_with(|| a.id.cmp(&b.id)));
    // Of those that may take `app`, one whose agent takes its figure first, then the one with the most free memory.
    let first = |app: &AppLoad, may_take: &dyn Fn(&PoolServer) -> bool| {
        let fit = quiet_ones.iter().filter(|s| s.room_for(app).is_some() && may_take(s));
        fit.min_by_key(|s| need(app).comes_last_on(s.takes_memory))
    };
    apps.iter().find_map(|(_, app)| {
        let spread_to = (from.takes_spreads && app.spreads())
            .then(|| first(at_home(pool, app), &|s| s.takes_spreads && may_join(pool, &app.project, s)));
        if let Some(to) = spread_to.flatten() {
            return Some(Scaling::Spread {
                from: from.id.clone(),
                to: to.id.clone(),
                project: app.project.clone(),
            });
        }
        let to = first(app, &|s| s.takes(app.environment)).filter(|_| moves && others && app.movable)?;
        Some(Scaling::Relieve {
            from: from.id.clone(),
            to: to.id.clone(),
            project: app.project.clone(),
            environment: app.environment,
        })
    })
}

/// Whether a server Weft made stands quiet already and only its kind of processor keeps busy `from`'s apps off it: one
/// more would relieve nothing either, and be followed by another until the account's limit.
pub(crate) fn made_for_nothing(policy: &ScalingPolicy, pool: &Pool, from: &PoolServer) -> bool {
    pool.servers.iter().any(|s| s.removable && !s.runs_builds_of(from) && quiet(s, policy))
}

/// The spread to end: the newest one starting or serving of a production whose servers are all quiet and whose
/// requests are not forecast to rise.
pub(crate) fn ending(policy: &ScalingPolicy, pool: &Pool) -> Option<Scaling> {
    pool.spreads
        .iter()
        .filter(|s| matches!(s.phase, SpreadPhase::Starting | SpreadPhase::Serving))
        .filter(|s| settled(policy, pool, &s.project))
        .max_by(|a, b| a.made_at.cmp(&b.made_at).then_with(|| a.server.cmp(&b.server)))
        .map(|s| Scaling::EndSpread { project: s.project.clone(), server: s.server.clone() })
}

/// What the autoscaler does for a team with no cloud to add servers in: it spreads a busy server's production across
/// the servers the team has, and ends a spread once its servers are quiet, and nothing else.
pub fn spreading(
    policy: &ScalingPolicy,
    pool: &Pool,
    last_action: Option<Timestamp>,
    now: Timestamp,
) -> Scaling {
    let cooling = last_action.is_some_and(|at| now.since(at) < policy.cooldown);
    let relieved = busy_ones(policy, pool).into_iter().find_map(|from| relief(policy, pool, from, false));
    let decision = relieved.or_else(|| ending(policy, pool));
    match decision {
        Some(_) if cooling => Scaling::Hold(HoldReason::CoolingDown),
        Some(decision) => decision,
        None => Scaling::Hold(HoldReason::Steady),
    }
}

/// Every server running `project`'s production, its home and its spreads alike.
pub(crate) fn servers_of<'a>(pool: &'a Pool, project: &ProjectId) -> Vec<&'a PoolServer> {
    pool.servers.iter().filter(|s| production_on(s, project).is_some()).collect()
}

/// `project`'s production as `server` runs it.
pub(crate) fn production_on<'a>(server: &'a PoolServer, project: &ProjectId) -> Option<&'a AppLoad> {
    server.load.apps.iter().find(|a| &a.project == project && a.environment == EnvTarget::Production)
}

/// `app` as its home runs it, for what a spread of it needs: the store asks the home, and a spread on an older agent may
/// have more set aside. `app` itself where its home is not in the pool.
fn at_home<'a>(pool: &'a Pool, app: &'a AppLoad) -> &'a AppLoad {
    let mut homes = pool.servers.iter().filter_map(|s| production_on(s, &app.project)).filter(|a| !a.spread);
    homes.next().unwrap_or(app)
}

/// Whether `server` runs any part of `project`'s production: its home, or a spread in any phase that still runs.
pub(crate) fn runs(pool: &Pool, project: &ProjectId, server: &ServerId) -> bool {
    pool.spreads.iter().any(|s| &s.project == project && &s.server == server && s.phase.runs())
        || pool.servers.iter().any(|s| &s.id == server && production_on(s, project).is_some())
}

/// Whether `server` may run a spread of `project`'s production beside the servers that run it: it runs no part of it,
/// and its processor is not known to differ from any of theirs, whose build it would take.
fn may_join(pool: &Pool, project: &ProjectId, server: &PoolServer) -> bool {
    !runs(pool, project, &server.id)
        && pool.servers.iter().filter(|s| runs(pool, project, &s.id)).all(|s| server.runs_builds_of(s))
}

/// Every server running `project`'s production has been quiet for the sustained window, and its requests are not
/// forecast to rise.
fn settled(policy: &ScalingPolicy, pool: &Pool, project: &ProjectId) -> bool {
    let on = servers_of(pool, project);
    let sustained = usize::from(policy.sustained_minutes.max(1));
    let rising = on.first().and_then(|s| production_on(s, project)).is_some_and(|app| {
        let (num, den) = growth(&app.requests, sustained, u64::from(policy.forecast_minutes));
        num > den
    });
    on.len() >= 2 && on.iter().all(|s| quiet(s, policy)) && !rising
}

/// The re-check of a spread at apply time: `from` is active, takes spreads and runs `project`'s production, which may
/// spread, and `to` is another active server that takes spreads, has room for it, runs no part of it and may
/// run its build.
pub(crate) fn may_spread(pool: &Pool, from: &ServerId, to: &ServerId, project: &ProjectId) -> bool {
    let active = |id: &ServerId| pool.servers.iter().find(|s| &s.id == id && s.state == PoolState::Active);
    let home = active(from).filter(|s| s.takes_spreads);
    let app = home.and_then(|s| s.load.apps.iter().find(|a| &a.project == project && a.spreads()));
    from != to
        && app.is_some_and(|app| {
            active(to).is_some_and(|s| {
                s.takes_spreads && s.room_for(at_home(pool, app)).is_some() && may_join(pool, project, s)
            })
        })
}

/// The re-check of a spread's end at apply time: the spread `project` has on `server` still starts or serves.
pub(crate) fn may_end(spreads: &[Spread], project: &ProjectId, server: &ServerId) -> bool {
    spreads.iter().any(|s| {
        &s.project == project
            && &s.server == server
            && matches!(s.phase, SpreadPhase::Starting | SpreadPhase::Serving)
    })
}

#[cfg(test)]
#[path = "autoscale_spread_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "autoscale_figures_tests.rs"]
mod figures_tests;
