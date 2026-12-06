//! `edge.feature` (decision 0086): servers Weft made in the scenario's cloud, each played through the agent API as
//! its agent would call it, and named by how much memory it reported, since ids come from a counter every scenario
//! shares. In the scenario's words, "the 4096 MB server" stands for that server's id.

use std::time::Duration;

use cucumber::{given, then, when};
use weft_contracts::AgentHello;
use weft_domain::TeamId;
use weft_ports::CloudStore;

use super::placement::agent_call;
use super::projects::weft;
use crate::world::{TOKEN, Weft};

/// What a server's agent says as it calls in.
#[derive(Clone, Copy)]
struct Says {
    edge_ready: bool,
    router_down: bool,
}

const WORKS: Says = Says { edge_ready: true, router_down: false };

async fn call_in(world: &Weft, server: &str, memory_mb: u64, says: Says) {
    let hello = AgentHello {
        server: server.to_owned(),
        version: Some("0.1.0".to_owned()),
        memory_mb: Some(memory_mb),
        address: None,
        folder: None,
        missing: Vec::new(),
        wait_seconds: None,
        routes: None,
        updates_itself: false,
        router_down: says.router_down,
        edge_ready: says.edge_ready,
        went_back: None,
        moves: Vec::new(),
        runs: false,
    };
    agent_call(world, "POST", "/v1/agent/claim".to_owned(), Some(serde_json::to_value(hello).unwrap())).await;
}

/// The id of the server that called in with `memory_mb`.
fn of(world: &Weft, memory_mb: u64) -> String {
    let found = world.other_servers.iter().find(|(_, mb)| *mb == memory_mb);
    found.map(|(id, _)| id.clone()).unwrap_or_else(|| panic!("no server called in with {memory_mb} MB"))
}

/// `text` with each "the N MB server" written as that server's id.
fn by_id(world: &Weft, text: &str) -> String {
    world
        .other_servers
        .iter()
        .fold(text.to_owned(), |text, (id, mb)| text.replace(&format!("the {mb} MB server"), id))
}

/// "4096", "4096 and 2048", "4096, 2048 and 1024".
fn sizes(list: &str) -> Vec<u64> {
    list.split([',', ' '])
        .filter(|word| !word.is_empty() && *word != "and")
        .map(|mb| mb.parse().unwrap())
        .collect()
}

#[given(regex = r"^the servers Weft made in hetzner have called in with (.+) MB$")]
async fn made_and_called_in(world: &mut Weft, list: String) {
    for memory_mb in sizes(&list) {
        let command = "weft servers create hetzner";
        let outcome = weft(world, command, TOKEN).await;
        assert_eq!(outcome.code, 0, "{outcome:?}");
        world.history.push((command.to_owned(), outcome));
        let id = super::clouds::created(world);
        world.other_servers.push((id.clone(), memory_mb));
        call_in(world, &id, memory_mb, WORKS).await;
    }
}

#[given(regex = r"^a server at (\S+) with (\d+) MB is connected$")]
async fn a_server_at_with(world: &mut Weft, address: String, memory_mb: u64) {
    world.server_address = Some(address.parse().unwrap());
    world.server_memory_mb = Some(memory_mb);
    super::builds::connect(world).await;
}

#[given(regex = r"^the (\d+) MB server's agent cannot add an edge address to its server$")]
async fn cannot_add_the_address(world: &mut Weft, memory_mb: u64) {
    call_in(world, &of(world, memory_mb), memory_mb, Says { edge_ready: false, router_down: false }).await;
}

#[when(regex = r"^the (\d+) MB server's agent says its router is down$")]
async fn router_down(world: &mut Weft, memory_mb: u64) {
    call_in(world, &of(world, memory_mb), memory_mb, Says { edge_ready: true, router_down: true }).await;
}

#[when(regex = r"^the (\d+) MB server's agent calls in$")]
async fn calls_in(world: &mut Weft, memory_mb: u64) {
    call_in(world, &of(world, memory_mb), memory_mb, WORKS).await;
}

/// Two minutes on the control plane's clock, in which every other server Weft made calls in.
#[when(regex = r"^the (\d+) MB server's agent stops calling for two minutes$")]
async fn stops_calling(world: &mut Weft, memory_mb: u64) {
    world.clock.as_ref().expect("the control plane is not running").advance(Duration::from_secs(120));
    let others: Vec<(String, u64)> =
        world.other_servers.iter().filter(|(_, mb)| *mb != memory_mb).cloned().collect();
    for (id, mb) in others {
        call_in(world, &id, mb, WORKS).await;
    }
}

#[when(regex = r"^I drain the (\d+) MB server$")]
async fn drain(world: &mut Weft, memory_mb: u64) {
    let command = format!("weft servers drain {}", of(world, memory_mb));
    let outcome = weft(world, &command, TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
}

/// One pass over every team's edge, as the control plane's loop makes every half minute: part of `Weft looks at
/// its servers`.
pub(super) async fn look_at_the_edge(world: &Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    for (team, outcome) in weft_control_plane::edge::edge_every_team(state).await {
        outcome.unwrap_or_else(|error| panic!("{team}'s edge: {error}"));
    }
}

#[then(regex = r#"^it prints "(.+)", each server by its id$"#)]
fn it_prints(world: &mut Weft, text: String) {
    let wanted = by_id(world, &text);
    let last = world.last.as_ref().expect("nothing was run");
    assert!(last.stdout.contains(&wanted), "{wanted:?} in:\n{}{}", last.stdout, last.stderr);
}

#[then(regex = r#"^`weft edge` says "(.+)", each server by its id$"#)]
async fn weft_edge_says(world: &mut Weft, text: String) {
    let wanted = by_id(world, &text);
    let outcome = weft(world, "weft edge", TOKEN).await;
    assert!(outcome.stdout.contains(&wanted), "{wanted:?} in:\n{}{}", outcome.stdout, outcome.stderr);
}

#[then(regex = r#"^`weft activity` says once "(.+)", each server by its id$"#)]
async fn activity_says_once(world: &mut Weft, text: String) {
    let wanted = by_id(world, &text);
    let outcome = weft(world, "weft activity", TOKEN).await;
    assert_eq!(outcome.stdout.matches(&wanted).count(), 1, "{wanted:?} once in:\n{}", outcome.stdout);
}

#[then(regex = r"^the cloud routes (\S+) to the (\d+) MB server$")]
async fn routes_to(world: &mut Weft, address: String, memory_mb: u64) {
    let cloud = world.cloud.as_ref().expect("no cloud");
    let floating = cloud.addresses().into_iter().find(|a| a.address.to_string() == address);
    let routed = floating.unwrap_or_else(|| panic!("the cloud holds no {address}")).routed_to;
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let made = state.clouds.servers(&TeamId::first()).await.unwrap();
    let to = made.into_iter().find(|m| Some(&m.machine) == routed.as_ref()).map(|m| m.id.to_string());
    assert_eq!(to, Some(of(world, memory_mb)), "{address} is routed to machine {routed:?}");
}

#[then("the cloud holds no edge address of Weft's")]
fn holds_no_address(world: &mut Weft) {
    let cloud = world.cloud.as_ref().expect("no cloud");
    assert!(cloud.addresses().is_empty(), "{:?}", cloud.addresses());
}
