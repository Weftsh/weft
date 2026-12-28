//! The loop over apps moving between servers (decision 0071, `specs/tla/Moves.tla`): every half minute, on every
//! control plane that runs, one look at every team's moves, drains, spreads (decision 0178) and deploys that wait for
//! memory (decision 0257) finds the teams with something due (`MovesLook`). Each of those takes one turn of
//! `Moving::step` and then of `Moving::make_room`, and before them of `MovesLed::lead`, `Moving::end_unrouted_spreads`
//! and `Moving::carry_unrouted`, on reads of its own. Before the teams, whatever moves, `FiguresOwed::settle` sets aside for each app what its live deploy
//! was handed (decision 0257, `specs/tla/AppMemory.tla`).
//! Two control planes taking a turn at once never take a step twice: each is a compare-and-set in the store.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;
use std::time::Duration;

use weft_application::moves_due::{drains, may_end};
use weft_application::{
    DeploysWait, FiguresOwed, LedBy, MovesLook, StillShort, Unrouted, short_of_memory, stopped_of,
    unrouted_of,
};
use weft_domain::{Move, ProjectId, ServerRecord, Spread, TeamId, Timestamp, failover};
use weft_ports::{AbuseStore, JobQueue, MoveStore, ProjectStore, ServerStore, SpreadStore};

use crate::http::lead_moves;
use crate::state::{AppState, Stores};

/// How often moves are looked at: a step waits on agents, which call in about this often.
pub const EVERY: Duration = Duration::from_secs(30);

/// The figures owed (`settle_figures`), then every team with a move in flight, a server draining, a spread or something
/// else due, of which those with something due take a turn: whether that changed something of the team, or why it could
/// not take its turn. One team's failure never keeps the others from theirs. A move booked, led, cancelled or ended
/// changes routing tables: that team's held claims look again at once. The apps that stay short of memory are kept for the
/// autoscaler, which adds a server for those that one helps.
pub async fn step_every_team<S: Stores>(state: &AppState<S>) -> Vec<(TeamId, Result<bool, String>)> {
    turns(state, LedBy::Anything).await
}

/// `step_every_team`, leading moves by `by` alone.
async fn turns<S: Stores>(state: &AppState<S>, by: LedBy) -> Vec<(TeamId, Result<bool, String>)> {
    let mut done = settle_figures(state).await;
    let names_published = state.names_published.load(Ordering::Relaxed);
    let Looked { teams, due, short, stopped } = match look(state, names_published).await {
        Ok(looked) => looked,
        Err(error) => {
            done.push((TeamId::first(), Err(error)));
            return done;
        }
    };
    let mut still_short = BTreeMap::new();
    for team in teams {
        if !due.contains(&team) {
            done.push((team, Ok(false)));
            continue;
        }
        let found = (short.get(&team).map_or(&[][..], Vec::as_slice), stopped.as_ref());
        let outcome = step_team(state, &team, names_published, by, found).await.map(|(changed, left)| {
            still_short.insert(team.clone(), left);
            changed
        });
        if outcome == Ok(true) {
            state.changes.announce(Some(&team)).await;
        }
        done.push((team, outcome));
    }
    state.without_server.still_short.keep(still_short);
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
/// same turn. The drains come before the apps with too little memory, since a server takes part in one move at a time:
/// `short` are the projects of those, as the look found them, and only says whose deploys to ask about, as `stopped` only
/// says whose moves to ask about. Whether it changed something, and the apps it leaves short.
async fn step_team<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    names_published: bool,
    by: LedBy,
    (short, stopped): (&[ProjectId], Option<&BTreeSet<ProjectId>>),
) -> Result<(bool, Vec<StillShort>), String> {
    // First, so that a move led now is seen as led by the rest of the turn.
    let led = lead_moves(state, team, None, by).await.map_err(|failure| failure.message().to_owned())?;
    let kept = state.kept_builds(team);
    let unrouted =
        Unrouted { deployments: &*state.deployments, abuse: &*state.reports, bucket: &kept, stopped };
    let moving = state.moving(team);
    let ended = moving.end_unrouted_spreads(&*state.reports).await.map_err(|e| e.to_string())?;
    let carried = moving.carry_unrouted(unrouted).await.map_err(|e| e.to_string())?;
    let builds = state.builds_kept(&kept);
    let stepped = moving.step(names_published, &builds).await.map_err(|e| e.to_string())?;
    let deploys = DeploysWait { jobs: &*state.jobs, builds: &builds, abuse: &*state.reports };
    let room = moving.make_room(short, deploys).await.map_err(|e| e.to_string())?;
    Ok((stepped || room.booked || led || carried || ended, room.still_short))
}

/// What one look at every team found.
#[derive(Debug, Default)]
struct Looked {
    /// The teams with a move in flight, a server draining or a spread (decision 0178), and those of `due`.
    teams: BTreeSet<TeamId>,
    /// Those of them with something due, which alone take a turn.
    due: BTreeSet<TeamId>,
    /// Each team's projects with an app that has less memory than they say: the ones its turn asks what waits for.
    short: BTreeMap<TeamId, Vec<ProjectId>>,
    /// The projects their teams stopped: the ones whose moves a turn asks about again. `None` where it could not be told:
    /// no agent sees the move of a stopped app, so each turn then asks for itself.
    stopped: Option<BTreeSet<ProjectId>>,
}

/// Looks once for every team. It says only who takes a turn and which projects that turn asks about, and hands on nothing
/// else it read: the look is old by the last team's turn (`specs/tla/UnroutedMoves.tla`). Where what is due cannot be
/// told, every team takes its turn, reads for itself which of its projects are stopped, and asks what waits for memory only
/// at the next pass.
async fn look<S: Stores>(state: &AppState<S>, names_published: bool) -> Result<Looked, String> {
    // ast-grep-ignore: every-teams-rows-for-one -- one look for every team, to tell which of them take a turn.
    let moves = state.servers.moving().await.map_err(|e| e.to_string())?;
    let fleet = state.servers.fleet(Timestamp::from_millis(0)).await.map_err(|e| e.to_string())?;
    // ast-grep-ignore: every-teams-rows-for-one -- the same look.
    let spreads = state.servers.spreads().await.map_err(|e| e.to_string())?;
    let mut teams = moving_teams(&moves, &fleet, &spreads);
    let told = teams_due(state, (&moves, &fleet, &spreads), names_published).await;
    let told = told.unwrap_or_else(|error| {
        tracing::warn!(error, "which teams' moves have something due cannot be told: each takes its turn");
        Looked { due: teams.clone(), ..Looked::default() }
    });
    // A deploy that waits for memory is a reason in a team that has nothing else going on.
    teams.extend(told.due.iter().cloned());
    Ok(Looked { teams, ..told })
}

/// The teams with something due by the moves, the fleet and the spreads just read, by where every app is and what its
/// project says, and by what else those ask for: a pass with no spread that may end reads no takedowns of spreads, and
/// one in which every app has the memory its project says does not read what waits. With them, `Looked::short` and
/// `Looked::stopped`.
async fn teams_due<S: Stores>(
    state: &AppState<S>,
    (moves, fleet, spreads): (&[Move], &[ServerRecord], &[Spread]),
    names_published: bool,
) -> Result<Looked, String> {
    // ast-grep-ignore: every-teams-rows-for-one -- the same look: where every app is.
    let placements = state.servers.placements().await.map_err(|e| e.to_string())?;
    // ast-grep-ignore: every-teams-rows-for-one -- the same look: the memory every project says, and which are stopped.
    let projects = state.projects.all().await.map_err(|e| e.to_string())?;
    let stopped = stopped_of(&projects);
    let unrouted = unrouted_of(moves, &*state.deployments, &*state.reports, &stopped).await;
    let unrouted = unrouted.map_err(|e| e.to_string())?;
    let now = state.clock.now();
    let short = short_of_memory(fleet, &placements, &projects);
    // Each once: a project's production and its previews may both be short.
    let ids: BTreeSet<(&TeamId, &ProjectId)> =
        short.iter().map(|app| (&app.project.team, &app.project.id)).collect();
    let mut of_teams: BTreeMap<TeamId, Vec<ProjectId>> = BTreeMap::new();
    for (team, id) in &ids {
        of_teams.entry((*team).clone()).or_default().push((*id).clone());
    }
    let ids: Vec<ProjectId> = of_teams.values().flatten().cloned().collect();
    let waiting = if ids.is_empty() {
        Vec::new()
    } else {
        state.jobs.waiting(&ids, now).await.map_err(|e| e.to_string())?
    };
    let spread: BTreeSet<ProjectId> =
        spreads.iter().filter(|s| may_end(s)).map(|s| s.project.clone()).collect();
    let spread: Vec<ProjectId> = spread.into_iter().collect();
    let taken_down = if spread.is_empty() {
        Vec::new()
    } else {
        state.reports.taken_down_of(&spread).await.map_err(|e| e.to_string())?
    };
    let look = MovesLook {
        moves,
        unrouted: &unrouted,
        fleet,
        placements: &placements,
        spreads,
        projects: &projects,
        taken_down: &taken_down,
        short: &short,
        waiting: &waiting,
    };
    let due = look.due(now, names_published);
    Ok(Looked { due, short: of_teams, stopped: Some(stopped), ..Looked::default() })
}

fn moving_teams(moving: &[Move], fleet: &[ServerRecord], spreads: &[Spread]) -> BTreeSet<TeamId> {
    let moves = moving.iter().filter(|m| m.phase.in_flight()).map(|m| &m.team);
    let drains = fleet.iter().filter(|s| drains(s)).map(|s| &s.team);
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
