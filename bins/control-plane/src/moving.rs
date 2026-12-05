//! The loop over apps moving between servers (decision 0071, `specs/tla/Moves.tla`): every half minute, on every
//! control plane that runs, each team with a move under way or a server draining takes one turn of `Moving::step`.
//! Two control planes taking a turn at once never take a step twice: each is a compare-and-set in the store.

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::time::Duration;

use weft_domain::{Standing, TeamId, Timestamp};
use weft_ports::{MoveStore, ServerStore};

use crate::state::{AppState, Stores};

/// How often moves are looked at: a step waits on agents, which call in about this often.
pub const EVERY: Duration = Duration::from_secs(30);

/// One turn for every team with a move in flight or a server draining: the teams whose turn changed where an app
/// runs or is going, or why one could not take its turn. One team's failure never keeps the others from theirs.
pub async fn step_every_team<S: Stores>(state: &AppState<S>) -> Vec<(TeamId, Result<bool, String>)> {
    let teams = match teams_moving(state).await {
        Ok(teams) => teams,
        Err(error) => return vec![(TeamId::first(), Err(error))],
    };
    let names_published = state.names_published.load(Ordering::Relaxed);
    let mut done = Vec::with_capacity(teams.len());
    for team in teams {
        let outcome = state.moving(&team).step(names_published).await.map_err(|e| e.to_string());
        done.push((team, outcome));
    }
    done
}

/// The teams with a move in flight or a server draining.
async fn teams_moving<S: Stores>(state: &AppState<S>) -> Result<BTreeSet<TeamId>, String> {
    let moving = state.servers.moving().await.map_err(|e| e.to_string())?;
    let mut teams: BTreeSet<TeamId> =
        moving.into_iter().filter(|m| m.phase.in_flight()).map(|m| m.team).collect();
    let fleet = state.servers.fleet(Timestamp::from_millis(0)).await.map_err(|e| e.to_string())?;
    teams.extend(fleet.into_iter().filter(|s| s.standing == Standing::Draining).map(|s| s.team));
    Ok(teams)
}

/// Takes a turn for every team every `EVERY` until the process stops, saying in its log what failed.
pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(EVERY).await;
        for (team, outcome) in step_every_team(&state).await {
            match outcome {
                // A move booked, cancelled or ended changes routing tables: the team's held claims look again.
                Ok(true) => state.changes.announce(Some(&team)).await,
                Ok(false) => {}
                Err(error) => eprintln!("moves: {team}: {error}"),
            }
        }
    }
}
