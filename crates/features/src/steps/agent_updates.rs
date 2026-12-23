//! `agent-updates.feature` (decision 0069): servers played through the agent API, each claiming as its agent would,
//! on the version it runs and saying it can update itself; the operator's `weft agents` against the control plane.

use std::collections::BTreeSet;
use std::time::Duration;

use cucumber::{given, then, when};
use weft_contracts::{AgentHello, Claimed, RolloutView, Update, WentBack};
use weft_domain::{AgentReport, ServerId, TeamId};
use weft_ports::{Clock, ServerStore};

use super::projects::weft;
use crate::world::{TOKEN, Weft};

/// The servers a scenario plays, and what the rollout told them.
#[derive(Debug, Default)]
pub(crate) struct Fleet {
    /// Each server and the agent version it runs.
    servers: Vec<(String, String)>,
    /// Every server told to take the release so far.
    told: BTreeSet<String>,
    /// What each server was told at the last round of claims.
    last_round: Vec<(String, Option<Update>)>,
    /// The server that went back from the release.
    went_back: Option<String>,
}

#[given(expr = "the control plane is running and names release {string}")]
async fn names_release(world: &mut Weft, release: String) {
    world.release = Some(release);
    super::projects::start_control_plane(world, false, false).await;
}

/// Servers whose agents have called in before, as every server does on each claim: known to the control plane, on
/// `version`, able to update themselves.
#[given(regex = r#"^(\d+) servers? (?:has|have) called in on agent "(.+)"$"#)]
async fn servers_called_in(world: &mut Weft, count: usize, version: String) {
    let state = world.control_plane.clone().expect("the control plane is not running");
    let now = world.clock.as_ref().expect("the control plane has a clock").now();
    let fleet = world.fleet.get_or_insert_with(Fleet::default);
    for n in 0..count {
        let id = format!("srv_{n:03}");
        let report = AgentReport { updates_itself: true, ..AgentReport::new(&version, None) };
        state.servers.seen(&ServerId::parse(&id).unwrap(), &TeamId::first(), &report, now).await.unwrap();
        fleet.servers.push((id, version.clone()));
    }
}

#[when("every server claims work")]
#[given("every server has claimed work")]
async fn every_server_claims(world: &mut Weft) {
    let servers = fleet(world).servers.clone();
    let mut round = Vec::new();
    for (server, version) in servers {
        let update = claim(world, &server, &version, None).await;
        round.push((server, update));
    }
    let fleet = fleet(world);
    for (server, update) in &round {
        if matches!(update, Some(Update::Take { .. })) {
            fleet.told.insert(server.clone());
        }
    }
    fleet.last_round = round;
}

/// Each server claims as time goes by, as it does all along: one that was quiet for minutes would not be moved.
#[when(regex = r"^(\d+) minutes? pass(?:es)?, every server claiming work$")]
async fn minutes_pass(world: &mut Weft, minutes: u64) {
    for _ in 0..minutes {
        world.clock.as_ref().expect("the control plane has a clock").advance(Duration::from_secs(60));
        every_server_claims(world).await;
    }
}

#[when(expr = "the servers told to take it claim work on agent {string}")]
async fn told_servers_claim_on(world: &mut Weft, version: String) {
    let told: Vec<String> = fleet(world).told.iter().cloned().collect();
    for server in told {
        assert_eq!(
            claim(world, &server, &version, None).await,
            None,
            "{server} runs the release: told nothing"
        );
        let fleet = fleet(world);
        if let Some((_, runs)) = fleet.servers.iter_mut().find(|(id, _)| *id == server) {
            runs.clone_from(&version);
        }
    }
}

#[when(
    regex = r#"^one server told to take it claims work on agent "(.+)", saying it went back from "(.+)" because "(.+)"$"#
)]
async fn one_goes_back(world: &mut Weft, runs: String, from: String, why: String) {
    let server = fleet(world).told.iter().next().cloned().expect("a server was told to take the release");
    let went_back = WentBack { version: from.into(), why: why.into(), unanswered: false };
    assert_eq!(claim(world, &server, &runs, Some(went_back)).await, None);
    fleet(world).went_back = Some(server);
}

#[then(regex = r#"^(\d+|no) servers? (?:is|are) told to take release "(.+)"$"#)]
fn told_this_round(world: &mut Weft, count: String, release: String) {
    let fleet = fleet(world);
    let told = fleet.last_round.iter().filter(|(_, update)| takes(update.as_ref(), &release)).count();
    assert_eq!(told, if count == "no" { 0 } else { count.parse().unwrap() }, "{:?}", fleet.last_round);
}

#[then(regex = r#"^(\d+) servers? (?:has|have) been told to take release "(.+)"$"#)]
fn told_so_far(world: &mut Weft, count: usize, _release: String) {
    assert_eq!(fleet(world).told.len(), count);
}

#[then(regex = r#"^`weft agents rollout` says "(.+)" is at (?:the )?(canary|early|all)$"#)]
async fn rollout_is_at(world: &mut Weft, release: String, stage: String) {
    let view = rollout(world).await;
    assert_eq!(view.release, release);
    assert_eq!(view.stage.as_deref(), Some(stage.as_str()), "{view:?}");
    assert!(!view.halted, "{view:?}");
    let text = weft(world, "weft agents rollout", TOKEN).await;
    assert!(text.stdout.starts_with(&format!("{release} reaches")), "{}", text.stdout);
}

#[then(expr = "`weft agents rollout` says it waits as {string}")]
async fn rollout_waits(world: &mut Weft, waiting: String) {
    assert_eq!(rollout(world).await.waiting.as_deref(), Some(waiting.as_str()));
    let text = weft(world, "weft agents rollout", TOKEN).await;
    assert!(text.stdout.contains(&format!("Waiting: {waiting}.")), "{}", text.stdout);
}

#[then(regex = r#"^`weft agents rollout` says it halted because (?:a server|it was) "(.+)"$"#)]
pub(super) async fn rollout_halted_because(world: &mut Weft, why: String) {
    let view = rollout(world).await;
    assert!(view.halted, "{view:?}");
    assert!(view.halted_because.as_deref().is_some_and(|said| said.contains(&why)), "{view:?}");
    let text = weft(world, "weft agents rollout", TOKEN).await;
    assert!(text.stdout.contains("is halted") && text.stdout.contains(&why), "{}", text.stdout);
}

#[then(expr = "a server that took it, claiming work on agent {string}, is told to go back")]
async fn took_it_goes_back(world: &mut Weft, runs: String) {
    let fleet = fleet(world);
    let server = fleet.told.iter().find(|s| Some(*s) != fleet.went_back.as_ref()).cloned();
    let server = server.expect("another server took the release");
    assert_eq!(claim(world, &server, &runs, None).await, Some(Update::GoBack));
}

#[then("a server that never took it is told nothing")]
async fn never_took_it(world: &mut Weft) {
    let fleet = fleet(world);
    let (server, runs) = fleet.servers.iter().find(|(s, _)| !fleet.told.contains(s)).cloned().unwrap();
    assert_eq!(claim(world, &server, &runs, None).await, None);
}

fn fleet(world: &mut Weft) -> &mut Fleet {
    world.fleet.get_or_insert_with(Fleet::default)
}

fn takes(update: Option<&Update>, release: &str) -> bool {
    matches!(update, Some(Update::Take { version, .. }) if version == release)
}

/// `server`'s agent asks for work on `runs`, as it does every few seconds; what it is told about its agent.
async fn claim(world: &Weft, server: &str, runs: &str, went_back: Option<WentBack>) -> Option<Update> {
    let hello = AgentHello {
        server: server.into(),
        version: Some(runs.into()),
        memory_mb: None,
        cpus: None,
        arch: None,
        address: None,
        folder: None,
        missing: Vec::new().into(),
        wait_seconds: None,
        routes: None,
        updates_itself: true,
        router_down: false,
        edge_ready: false,
        edge_address: None,
        went_back,
        moves: Vec::new().into(),
        runs: false,
        builds_ahead: false,
        takes_folders: false,
        spreads: false,
        plain_processes: false,
        router_key: None,
        bucket_away: None,
        router_version: None,
        routes_unread: None,
    };
    let body = super::placement::agent_call(
        world,
        "POST",
        "/v1/agent/claim".to_owned(),
        Some(serde_json::to_value(hello).unwrap()),
    );
    let claimed: Claimed = serde_json::from_str(&body.await).unwrap();
    claimed.update
}

pub(super) async fn rollout(world: &Weft) -> RolloutView {
    let outcome = weft(world, "weft agents rollout --json", TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    serde_json::from_str(&outcome.stdout).unwrap()
}
