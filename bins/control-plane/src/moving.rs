//! The loop over apps moving between servers (decision 0071, `specs/tla/Moves.tla`): every half minute, on every
//! control plane that runs, each team with a move under way, a server draining or a spread (decision 0178) takes one
//! turn of `Moving::step`, and before it of `Moving::end_unrouted_spreads` and `Moving::carry_unrouted`.
//! Two control planes taking a turn at once never take a step twice: each is a compare-and-set in the store.

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::time::Duration;

use weft_application::Unrouted;
use weft_domain::{Move, ServerRecord, Spread, Standing, TeamId, Timestamp};
use weft_ports::{MoveStore, ServerStore, SpreadStore};

use crate::state::{AppState, Stores};

/// How often moves are looked at: a step waits on agents, which call in about this often.
pub const EVERY: Duration = Duration::from_secs(30);

/// One turn for every team with a move in flight, a server draining or a spread: the teams whose turn changed
/// where an app runs or is going, or why one could not take its turn. One team's failure never keeps the others from theirs. A
/// move booked, cancelled or ended changes routing tables: that team's held claims look again at once.
pub async fn step_every_team<S: Stores>(state: &AppState<S>) -> Vec<(TeamId, Result<bool, String>)> {
    let teams = match teams_moving(state).await {
        Ok(teams) => teams,
        Err(error) => return vec![(TeamId::first(), Err(error))],
    };
    let names_published = state.names_published.load(Ordering::Relaxed);
    let mut done = Vec::with_capacity(teams.len());
    for team in teams {
        let outcome = step_team(state, &team, names_published).await;
        if outcome == Ok(true) {
            state.changes.announce(Some(&team)).await;
        }
        done.push((team, outcome));
    }
    done
}

/// One team's turn. The spreads and moves no agent sees go first, so a server they leave free books its next app in the
/// same turn.
async fn step_team<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    names_published: bool,
) -> Result<bool, String> {
    // One that cannot be read is not "none", which would end a drain: only what hangs on it waits for the next turn.
    let bucket = match state.storage(team).connection().await {
        Ok(connected) => Some(connected.is_some()),
        Err(error) => {
            eprintln!("moves: {team}: {error}");
            None
        }
    };
    let unrouted = Unrouted { deployments: &*state.deployments, abuse: &*state.reports, bucket };
    let moving = state.moving(team);
    let ended = moving.end_unrouted_spreads(&*state.reports).await.map_err(|e| e.to_string())?;
    let carried = moving.carry_unrouted(unrouted).await.map_err(|e| e.to_string())?;
    Ok(moving.step(names_published, &state.builds_kept(bucket)).await.map_err(|e| e.to_string())?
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

/// Takes a turn for every team every `EVERY` until the process stops, saying in its log what failed.
pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(EVERY).await;
        for (team, outcome) in step_every_team(&state).await {
            if let Err(error) = outcome {
                eprintln!("moves: {team}: {error}");
            }
        }
    }
}

#[cfg(test)]
#[path = "moving_tests.rs"]
mod tests;
