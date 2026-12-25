//! The loop over apps moving between servers (decision 0071, `specs/tla/Moves.tla`): every half minute, on every
//! control plane that runs, each team with a move under way, a server draining or a spread (decision 0178) takes one
//! turn of `Moving::step`, and before it of `MovesLed::lead`, `Moving::end_unrouted_spreads` and
//! `Moving::carry_unrouted`. Before the teams, whatever moves, `FiguresOwed::settle` sets aside for each app what its
//! live deploy was handed (decision 0257, `specs/tla/AppMemory.tla`).
//! Two control planes taking a turn at once never take a step twice: each is a compare-and-set in the store.

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::time::Duration;

use weft_application::{FiguresOwed, LedBy, Unrouted};
use weft_domain::{Move, ServerRecord, Spread, Standing, TeamId, Timestamp, failover};
use weft_ports::{MoveStore, ServerStore, SpreadStore};

use crate::http::lead_moves;
use crate::state::{AppState, Stores};

/// How often moves are looked at: a step waits on agents, which call in about this often.
pub const EVERY: Duration = Duration::from_secs(30);

/// The figures owed (`settle_figures`), and one turn for every team with a move in flight, a server draining or a
/// spread: the teams that either changed something of, or why one could not take its turn. One team's failure never
/// keeps the others from theirs. A move booked, led, cancelled or ended changes routing tables: that team's held claims
/// look again at once.
pub async fn step_every_team<S: Stores>(state: &AppState<S>) -> Vec<(TeamId, Result<bool, String>)> {
    turns(state, LedBy::Anything).await
}

/// `step_every_team`, leading moves by `by` alone.
async fn turns<S: Stores>(state: &AppState<S>, by: LedBy) -> Vec<(TeamId, Result<bool, String>)> {
    let mut done = settle_figures(state).await;
    let teams = match teams_moving(state).await {
        Ok(teams) => teams,
        Err(error) => {
            done.push((TeamId::first(), Err(error)));
            return done;
        }
    };
    let names_published = state.names_published.load(Ordering::Relaxed);
    for team in teams {
        let outcome = step_team(state, &team, names_published, by).await;
        if outcome == Ok(true) {
            state.changes.announce(Some(&team)).await;
        }
        done.push((team, outcome));
    }
    done
}

/// Sets less aside for each app that is owed it, in whichever team, moving or not: the teams it did so for, whose held
/// claims look again, so that their servers hear the new figure. First, so that what it frees may be booked in this
/// pass.
async fn settle_figures<S: Stores>(state: &AppState<S>) -> Vec<(TeamId, Result<bool, String>)> {
    let owed = FiguresOwed {
        servers: &*state.servers,
        deployments: &*state.deployments,
        projects: &*state.projects,
    };
    match owed.settle().await {
        Ok(teams) => {
            for team in &teams {
                state.changes.announce(Some(team)).await;
            }
            teams.into_iter().map(|team| (team, Ok(true))).collect()
        }
        Err(error) => vec![(TeamId::first(), Err(error.to_string()))],
    }
}

/// One team's turn. The spreads and moves no agent sees go first, so a server they leave free books its next app in the
/// same turn.
async fn step_team<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    names_published: bool,
    by: LedBy,
) -> Result<bool, String> {
    // First, so that a move led now is seen as led by the rest of the turn.
    let led = lead_moves(state, team, None, by).await.map_err(|failure| failure.message().to_owned())?;
    // One that cannot be read is not "none", which would end a drain: only what hangs on it waits for the next turn.
    let bucket = match state.storage(team).connection().await {
        Ok(connected) => Some(connected.is_some()),
        Err(error) => {
            tracing::warn!(%team, %error, "whether a team has a bucket is read again on its next turn");
            None
        }
    };
    let unrouted = Unrouted { deployments: &*state.deployments, abuse: &*state.reports, bucket };
    let moving = state.moving(team);
    let ended = moving.end_unrouted_spreads(&*state.reports).await.map_err(|e| e.to_string())?;
    let carried = moving.carry_unrouted(unrouted).await.map_err(|e| e.to_string())?;
    Ok(moving.step(names_published, &state.builds_kept(bucket)).await.map_err(|e| e.to_string())?
        || led
        || carried
        || ended)
}

/// The teams with a move in flight, a server draining or a spread (decision 0178): one leaving is taken on, and one of a
/// project that spreads no more is ended.
async fn teams_moving<S: Stores>(state: &AppState<S>) -> Result<BTreeSet<TeamId>, String> {
    let moving = state.servers.moving().await.map_err(|e| e.to_string())?;
    let fleet = state.servers.fleet(Timestamp::from_millis(0)).await.map_err(|e| e.to_string())?;
    let spreads = state.servers.spreads().await.map_err(|e| e.to_string())?;
    Ok(moving_teams(&moving, &fleet, &spreads))
}

fn moving_teams(moving: &[Move], fleet: &[ServerRecord], spreads: &[Spread]) -> BTreeSet<TeamId> {
    let moves = moving.iter().filter(|m| m.phase.in_flight()).map(|m| &m.team);
    let drains = fleet.iter().filter(|s| s.standing == Standing::Draining).map(|s| &s.team);
    moves.chain(drains).chain(spreads.iter().map(|s| &s.team)).cloned().collect()
}

/// Takes a turn for every team every `EVERY` until the process stops, saying in its log what failed. In its first minute
/// no agent's silence leads a move: after an outage of every control plane, every agent has been quiet.
pub async fn run<S: Stores>(state: AppState<S>) {
    let started = state.clock.now();
    loop {
        tokio::time::sleep(EVERY).await;
        for (team, outcome) in turns(&state, led_by(started, state.clock.now())).await {
            if let Err(error) = outcome {
                tracing::error!(%team, error, "a team's moves were not taken on");
            }
        }
    }
}

/// What a control plane that started at `started` leads moves by at `now`.
fn led_by(started: Timestamp, now: Timestamp) -> LedBy {
    if failover::in_grace(started, now) { LedBy::Certificates } else { LedBy::Anything }
}

#[cfg(test)]
#[path = "moving_tests.rs"]
mod tests;
