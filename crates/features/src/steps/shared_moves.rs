//! `moves.feature`: production and the preview it was promoted from, one revision, moving one after the other
//! (`specs/tla/SharedMoves.tla`).

use std::time::{Duration, Instant};

use cucumber::{given, then, when};
use weft_domain::{
    EnvTarget, Move, MoveCause, MoveId, MovePhase, Need, ProjectId, RevisionId, ServerId, TeamId,
};
use weft_ports::{Clock, MoveStore, ServerStore};

use super::pool::{WITHIN, runs_a_process_of, server};
use super::projects::weft;
use crate::world::{TOKEN, Weft};

async fn shop(world: &Weft) -> ProjectId {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    state.projects().get(&TeamId::first(), "shop").await.unwrap().id
}

/// Runs `weft <command>` until `done` finds in its answer what it waits for.
async fn eventually(world: &mut Weft, command: &str, done: impl Fn(&serde_json::Value) -> bool) {
    let deadline = Instant::now() + WITHIN;
    loop {
        let outcome = weft(world, command, TOKEN).await;
        let answer = serde_json::from_str(&outcome.stdout).unwrap_or_default();
        if done(&answer) {
            return;
        }
        assert!(Instant::now() < deadline, "{command}: {outcome:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[given(regex = r"^shop's production on (srv_\d+) runs the preview of branch (\S+), promoted$")]
async fn runs_a_promoted_preview(world: &mut Weft, on: String, branch: String) {
    let outcome = weft(world, &format!("weft --json deploy shop --branch {branch}"), TOKEN).await;
    let made: serde_json::Value = serde_json::from_str(&outcome.stdout).expect(&outcome.stdout);
    let id = made["id"].as_str().expect(&outcome.stdout).to_owned();
    eventually(world, "weft --json deployments list shop", |all| {
        let ours = all.as_array().into_iter().flatten().find(|d| d["id"] == id.as_str());
        ours.is_some_and(|d| d["status"] == "ready")
    })
    .await;
    super::promoted::points_at(world, &RevisionId::parse(&id).unwrap()).await;
    let project = shop(world).await;
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let placed = state.servers.placements().await.unwrap();
    let on_it = placed.iter().filter(|p| p.project == project && p.server.as_str() == on).count();
    assert_eq!(on_it, 2, "production and the previews are not both on {on}: {placed:?}");
}

/// Books the move as the autoscaler does for a busy server: one app of it, the others staying; and makes it known to
/// the team's held claims as the autoscaler does, where it once waited out their hold, most of what a step waits.
#[when(regex = r"^the autoscaler moves shop's (production|previews) from (srv_\d+) to (srv_\d+)$")]
async fn the_autoscaler_moves(world: &mut Weft, app: String, from: String, to: String) {
    let environment = if app == "production" { EnvTarget::Production } else { EnvTarget::Preview };
    book(world, environment, &from, &to).await;
}

pub(super) async fn book(world: &Weft, environment: EnvTarget, from: &str, to: &str) {
    let project = shop(world).await;
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let now = world.clock.as_ref().expect("the control plane is not running").now();
    let booking = Move {
        id: MoveId::parse("mov_relief").unwrap(),
        team: TeamId::first(),
        project,
        environment,
        from: ServerId::parse(from).unwrap(),
        to: ServerId::parse(to).unwrap(),
        memory_mb: Need::for_environment(environment).memory_mb,
        phase: MovePhase::Booked,
        cause: MoveCause::Autoscaler,
        booked_at: now,
        changed_at: now,
        names_at: None,
        led_at: None,
        why: None,
    };
    assert!(state.servers.book(booking).await.unwrap(), "the move was not booked");
    state.changes.announce(Some(&TeamId::first())).await;
}

/// Placed there, and the server says they run.
#[then(regex = r"^shop's previews run on (srv_\d+)$")]
async fn previews_run_on(world: &mut Weft, id: String) {
    let project = shop(world).await;
    let deadline = Instant::now() + WITHIN;
    loop {
        let state = world.control_plane.as_ref().expect("the control plane is not running");
        let moves = state.servers.moving().await.unwrap();
        let previews = moves.iter().find(|m| m.project == project && m.environment == EnvTarget::Preview);
        if previews.is_some_and(|m| m.to.as_str() == id && m.phase == MovePhase::Started) {
            return;
        }
        assert!(Instant::now() < deadline, "shop's previews are not on {id}: {moves:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The previews are placed there yet, and the server runs a process of shop's for them.
#[then(regex = r"^(srv_\d+) still runs shop's previews$")]
async fn still_runs_previews(world: &mut Weft, id: String) {
    let project = shop(world).await;
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let placed = state.servers.placements().await.unwrap();
    let previews = placed.iter().find(|p| p.project == project && p.environment == EnvTarget::Preview);
    assert_eq!(previews.map(|p| p.server.as_str()), Some(id.as_str()), "{placed:?}");
    assert!(runs_a_process_of(world, &id, project.as_str()), "{id} runs nothing of shop's");
}

/// Kills every process of shop's on `id`, as a crash would.
#[when(regex = r"^shop's processes on (srv_\d+) die$")]
async fn processes_die(world: &mut Weft, id: String) {
    let project = shop(world).await;
    let died = super::uptime::kill_all_of(&project, server(world, &id).data.path());
    world.died.extend(died);
}
