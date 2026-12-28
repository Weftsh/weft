//! `moves.feature`: apps moving between real servers (decision 0071), each with its agent and router (`pool.rs`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use cucumber::{given, then, when};
use weft_domain::{EnvTarget, Move, MovePhase, TeamId};
use weft_ports::{MoveStore, ServerStore};

use super::builds::ask;
use super::pool::{WITHIN, everyone_calls_in, join, pool, server, watch};
use super::projects::weft;
use super::traffic::by_status;
use crate::world::{TOKEN, Weft};

/// shop's production, as browsers ask for it, and what it answers there.
pub(super) const SHOP: &str = "shop.weft.test";
pub(super) const ANSWER: &str = "hello at /";

/// shop is deployed, and runs on the one server it is placed on.
pub(super) async fn deploy_shop(world: &mut Weft, on: &str) {
    deploy_shop_by(world, "weft deploy shop", on).await;
}

/// shop is deployed by `command`, and runs on the one server it is placed on.
pub(super) async fn deploy_shop_by(world: &mut Weft, command: &str, on: &str) {
    let outcome = weft(world, command, TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    eventually_served_by(world, on).await;
    watch(world).await;
}

/// Whether shop's production is placed on `id`, and `id`'s router answers for it.
async fn served_by(world: &Weft, id: &str) -> Result<(), String> {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap();
    let placements = state.servers.placements().await.unwrap();
    let placed = placements
        .iter()
        .find(|p| p.project == project.id && p.environment == EnvTarget::Production)
        .map(|p| p.server.to_string());
    if placed.as_deref() != Some(id) {
        let moves = state.servers.moving().await.unwrap();
        let said = weft_ports::ActivityStore::recent(&*state.activity, &TeamId::first(), 5).await;
        return Err(format!("shop's production is placed on {placed:?}, moving: {moves:?}; {said:?}"));
    }
    let host = super::hosts::scoped_host(world, SHOP).await;
    let server = server(world, id);
    if let (Some(at), Some(authority)) = (server.https, &world.authority) {
        let answer = super::https::answer_at(at, &authority.root_pem(), &host, "").await;
        let served = answer.as_ref().is_ok_and(|answer| super::visitors::answers(answer));
        return if served { Ok(()) } else { Err(format!("{id}'s router answered {answer:?}")) };
    }
    let answer = ask(Arc::clone(&server.router), &format!("{host}/"), &[]).await;
    if answer != (200, ANSWER.to_owned()) {
        return Err(format!("{id}'s router answered {answer:?}"));
    }
    Ok(())
}

async fn eventually_served_by(world: &Weft, id: &str) {
    let deadline = Instant::now() + WITHIN;
    while let Err(why) = served_by(world, id).await {
        assert!(Instant::now() < deadline, "{why}");
        super::moves_https::an_order_takes_its_time(world);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[given(regex = r"^(srv_\d+) with (\d+) MB runs shop's production$")]
async fn runs_shops_production(world: &mut Weft, id: String, memory_mb: u64) {
    join(world, &id, memory_mb).await;
    deploy_shop(world, &id).await;
}

#[given(regex = r"^(srv_\d+|the server Weft made) with (\d+) MB is connected$")]
async fn is_connected(world: &mut Weft, id: String, memory_mb: u64) {
    join(world, &named(world, &id), memory_mb).await;
}

/// The server Weft made in the scenario's cloud, with more room than any other, so shop is placed there.
#[given("a server Weft made runs shop's production")]
async fn a_made_server_runs_shop(world: &mut Weft) {
    let command = "weft servers create hetzner";
    let outcome = weft(world, command, TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    world.history.push((command.to_owned(), outcome));
    let id = super::clouds::created(world);
    join(world, &id, 8192).await;
    deploy_shop(world, &id).await;
}

pub(super) fn named(world: &Weft, server: &str) -> String {
    match server {
        "the server Weft made" | "the server that holds the edge address" => super::clouds::created(world),
        id => id.to_owned(),
    }
}

/// A request every 10 ms through the router of `server`, until a step stops them.
#[given(regex = r"^requests for shop keep arriving at (srv_\d+|the server Weft made)$")]
async fn requests_keep_arriving(world: &mut Weft, at: String) {
    let router = Arc::clone(&server(world, &named(world, &at)).router);
    let host = super::hosts::scoped_host(world, SHOP).await;
    let pool = world.pool.as_mut().expect("no servers of this scenario's are running");
    let (stop, answered) = (Arc::new(AtomicBool::new(false)), Arc::clone(&pool.answered));
    let stopped = Arc::clone(&stop);
    let traffic = tokio::spawn(async move {
        while !stopped.load(Ordering::SeqCst) {
            let answer = ask(Arc::clone(&router), &format!("{host}/"), &[]).await;
            answered.lock().unwrap().push(answer);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    pool.traffic = Some((stop, traffic));
}

/// Once shop runs on the server it moved to, the requests still arriving at the one it left go on to it: twenty
/// more are answered, then they stop, as they do once the names point at the new server.
async fn stop_requests(world: &mut Weft) {
    let pool = world.pool.as_mut().expect("no servers of this scenario's are running");
    let Some((stop, traffic)) = pool.traffic.take() else { return };
    let enough = pool.answered.lock().unwrap().len() + 20;
    let deadline = Instant::now() + WITHIN;
    while pool.answered.lock().unwrap().len() < enough {
        assert!(Instant::now() < deadline, "requests stopped being answered: {}", by_status(&pool.answered));
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    stop.store(true, Ordering::SeqCst);
    traffic.await.unwrap();
}

#[then("no request for shop failed")]
async fn no_request_failed(world: &mut Weft) {
    stop_requests(world).await;
    let answered = pool(world).answered.lock().unwrap().clone();
    let failed: Vec<_> = answered.iter().filter(|a| **a != (200, ANSWER.to_owned())).collect();
    assert!(failed.is_empty(), "{} of {} requests failed: {failed:?}", failed.len(), answered.len());
}

#[then(
    regex = r"^shop's production is (?:still )?served by (srv_\d+|the server that holds the edge address)$"
)]
async fn is_served_by(world: &mut Weft, id: String) {
    eventually_served_by(world, &named(world, &id)).await;
}

/// shop ran on `from`, then on `to`, and never on both at once.
#[then(regex = r"^(srv_\d+) stopped shop before (srv_\d+) started it$")]
fn stopped_before_started(world: &mut Weft, from: String, to: String) {
    let seen = pool(world).seen.lock().unwrap().clone();
    assert!(seen.iter().all(|on| on.len() < 2), "shop ran on two servers at once: {seen:?}");
    let first = |id: &str| seen.iter().position(|on| on.iter().any(|s| s == id));
    let (left, arrived) = (first(&from), first(&to));
    assert!(left.is_some() && arrived.is_some() && left < arrived, "{seen:?}");
}

/// The move of shop onto `to` reaches the target, then its forwarding window passes: the names point at `to`, so
/// requests stop arriving at the server it left, and the control plane's loop ends the move.
#[when(regex = r"^shop's move to (srv_\d+) is over$")]
async fn the_move_is_over(world: &mut Weft, to: String) {
    let state = world.control_plane.clone().expect("the control plane is not running");
    let deadline = Instant::now() + WITHIN;
    loop {
        let moving = state.servers.moving().await.unwrap();
        let Some(shop) = moving.into_iter().find(|m| m.to.as_str() == to && m.phase.in_flight()) else {
            let activity = weft(world, "weft activity", TOKEN).await.stdout;
            panic!("nothing is moving to {to}; the activity log says:\n{activity}");
        };
        if shop.phase == MovePhase::Started {
            break;
        }
        assert!(Instant::now() < deadline, "the move of shop to {to} is at {:?}", shop.phase);
        play_part(world, &shop).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    stop_requests(world).await;
    // These routers serve no TLS, so minutes later nothing was said of a certificate, and visitors are led to the new
    // server. Ten minutes after that the one it left forwards no more.
    for (minutes, turns) in [(4, 1), (11, 2)] {
        let clock = world.clock.as_ref().expect("the control plane is not running");
        clock.advance(Duration::from_secs(minutes * 60));
        everyone_calls_in(world).await;
        for _ in 0..turns {
            weft_control_plane::moving::step_every_team(&state).await;
        }
    }
    let moving = state.servers.moving().await.unwrap();
    assert!(moving.iter().all(|m| m.to.as_str() != to || !m.phase.in_flight()), "{moving:?}");
}

/// A target played through the agent API takes its part in `moved`, as its agent would: it says it staged the build
/// once the move is booked, and that it runs the app once the server it leaves has stopped it. A real server does
/// its own part.
async fn play_part(world: &Weft, moved: &Move) {
    let to = moved.to.as_str();
    let Some((_, memory_mb)) = world.other_servers.iter().find(|(id, _)| id == to) else { return };
    let reached = match moved.phase {
        MovePhase::Booked => "staged",
        MovePhase::Switched => "running",
        _ => return,
    };
    let moves = serde_json::json!([{ "id": moved.id.as_str(), "reached": reached }]);
    let hello =
        serde_json::json!({ "server": to, "memory_mb": memory_mb, "address": PLAYED, "moves": moves });
    super::placement::agent_call(world, "POST", "/v1/agent/claim".to_owned(), Some(hello)).await;
}

/// Where a server played through the agent API says it is.
const PLAYED: &str = "203.0.113.2";

/// What `weft servers list` prints under `id`'s row.
pub(super) async fn under(world: &mut Weft, id: &str) -> Vec<String> {
    let outcome = weft(world, "weft servers list", TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let lines: Vec<&str> = outcome.stdout.lines().collect();
    let at = lines.iter().position(|l| l.starts_with(&format!("{id} "))).expect(&outcome.stdout);
    lines.iter().skip(at + 1).take_while(|l| l.starts_with("    ")).map(|l| l.trim().to_owned()).collect()
}

#[then(regex = r#"^`weft servers list` shows (srv_\d+) as "([^"]+)", running nothing$"#)]
async fn listed_running_nothing(world: &mut Weft, id: String, status: String) {
    let outcome = weft(world, "weft --json servers list", TOKEN).await;
    let list: serde_json::Value = serde_json::from_str(&outcome.stdout).expect(&outcome.stdout);
    let row = list.as_array().unwrap().iter().find(|s| s["id"] == id.as_str()).expect(&outcome.stdout);
    assert_eq!(row["status"], status.as_str(), "{row}");
    assert!(row["apps"].as_array().is_none_or(Vec::is_empty), "{row}");
}

#[then(regex = r#"^(srv_\d+) is "([^"]+)", and no app moves$"#)]
async fn no_app_moves(world: &mut Weft, id: String, status: String) {
    let outcome = weft(world, "weft --json servers list", TOKEN).await;
    let list: serde_json::Value = serde_json::from_str(&outcome.stdout).expect(&outcome.stdout);
    let servers = list.as_array().unwrap();
    let row = servers.iter().find(|s| s["id"] == id.as_str()).expect(&outcome.stdout);
    assert_eq!(row["status"], status.as_str(), "{row}");
    assert!(servers.iter().all(|s| s["moving"].as_array().is_none_or(Vec::is_empty)), "{list}");
}

#[then(regex = r#"^`weft servers list` says "([^"]+)" under (srv_\d+) and (srv_\d+)$"#)]
async fn the_list_says_under_both(world: &mut Weft, text: String, one: String, other: String) {
    for id in [one, other] {
        let lines = under(world, &id).await;
        assert!(lines.contains(&text), "under {id}: {lines:?}");
    }
}

#[then(
    regex = r"^`weft servers list` says under (srv_\d+) that it forwards (\S+) until its A record points at (srv_\d+)'s address$"
)]
async fn the_list_says_it_forwards(world: &mut Weft, id: String, domain: String, to: String) {
    let outcome = weft(world, "weft --json servers list", TOKEN).await;
    let list: serde_json::Value = serde_json::from_str(&outcome.stdout).expect(&outcome.stdout);
    let address =
        list.as_array().unwrap().iter().find(|s| s["id"] == to.as_str()).expect(&outcome.stdout)["address"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| panic!("{to} has said no address: {}", outcome.stdout));
    let lines = under(world, &id).await;
    let line = format!("forwards {domain} until its A record points at {address}");
    assert!(lines.contains(&line), "under {id}: {lines:?}");
}

#[then(regex = r"^`weft activity` says the move of shop to (srv_\d+) stopped, and why$")]
async fn the_activity_says_it_stopped(world: &mut Weft, to: String) {
    let deadline = Instant::now() + WITHIN;
    let said = format!("stopped moving shop's production to {to}: it stays on");
    let why = format!("{to} could not stage its build:");
    loop {
        let outcome = weft(world, "weft activity", TOKEN).await;
        if outcome.stdout.contains(&said) && outcome.stdout.contains(&why) {
            return;
        }
        assert!(Instant::now() < deadline, "{}", outcome.stdout);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[given(regex = r"^the repository \S+ can no longer be read$")]
fn can_no_longer_be_read(world: &mut Weft) {
    world.source.as_ref().expect("no server is connected").reachable(false);
}

#[then(regex = r"^(srv_\d+) ran no build for shop$")]
fn ran_no_build(world: &mut Weft, id: String) {
    assert_eq!(server(world, &id).fetched.all(), Vec::new(), "{id} fetched the repository to build it");
}

/// `id` built shop again from exactly the commit the server it moved off had built: it asked for that commit.
#[then(regex = r"^(srv_\d+) built the commit (srv_\d+) had built$")]
fn built_the_same_commit(world: &mut Weft, id: String, first: String) {
    let built = server(world, &first).fetched.all();
    let commit = built.first().map(|(_, got)| got.clone()).unwrap_or_else(|| panic!("{first} built nothing"));
    assert_eq!(server(world, &id).fetched.all(), vec![(Some(commit.clone()), commit)]);
}
