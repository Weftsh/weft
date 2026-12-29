//! `edge.feature` (decision 0086): servers Weft made in the scenario's cloud, each played through the agent API as
//! its agent would call it, and named by how much memory it reported, since ids come from a counter every scenario
//! shares. In the scenario's words, "the 4096 MB server" stands for that server's id; each says it is at
//! 198.51.100.N, N its memory in GB, where its router answers until the scenario says it does not. The scenario's
//! connected server is the one with the memory it was given.

use core::net::IpAddr;
use std::time::Duration;

use cucumber::{given, then, when};
use weft_application::server_keys::ServerKeys;
use weft_contracts::{AgentHello, EdgePass, RoutingTable};
use weft_domain::TeamId;
use weft_ports::{CloudStore, ProviderError, SpreadStore};

use super::failover::STARTED;
use super::placement::{agent_call, agent_call_with};
use super::projects::weft;
use crate::world::{TOKEN, Weft};

/// What a server's agent says as it calls in.
#[derive(Clone, Copy)]
struct Says {
    edge_ready: bool,
    router_down: bool,
    spreads: bool,
    /// Whether its routing table reaches it.
    fetches: bool,
}

const WORKS: Says = Says { edge_ready: true, router_down: false, spreads: false, fetches: true };

/// As an agent's turn: it fetches its routing table and then calls, saying the edge address in the table it has.
async fn call_in(world: &Weft, server: &str, memory_mb: u64, says: Says) {
    let fetches = !world.without_a_table.contains(server);
    let edge = if fetches { table_for(world, server).await.edge } else { None };
    let hello = AgentHello {
        server: server.into(),
        version: Some("0.1.0".into()),
        memory_mb: Some(memory_mb),
        cpus: None,
        arch: None,
        address: Some(address_of(memory_mb)),
        folder: None,
        missing: Vec::new().into(),
        wait_seconds: None,
        routes: None,
        updates_itself: false,
        router_down: says.router_down,
        edge_ready: says.edge_ready,
        edge_address: edge.map(|role| role.address),
        went_back: None,
        apps_silent: None,
        moves: Vec::new().into(),
        runs: false,
        builds_ahead: false,
        takes_folders: false,
        takes_memory: false,
        runs_services: false,
        spreads: says.spreads,
        plain_processes: false,
        router_key: Some(router_key(memory_mb)),
        bucket_away: None,
        router_version: None,
        routes_unread: None,
    };
    agent_call(world, "POST", "/v1/agent/claim".to_owned(), Some(serde_json::to_value(hello).unwrap())).await;
}

/// Where the server with `memory_mb` says it is reached.
fn address_of(memory_mb: u64) -> IpAddr {
    IpAddr::from([198, 51, 100, u8::try_from(memory_mb / 1024).unwrap()])
}

/// The id of the server that called in with `memory_mb`, or of the scenario's connected server.
fn of(world: &Weft, memory_mb: u64) -> String {
    if world.server_memory_mb == Some(memory_mb) {
        return "srv_1".to_owned();
    }
    let found = world.other_servers.iter().find(|(_, mb)| *mb == memory_mb);
    found.map(|(id, _)| id.clone()).unwrap_or_else(|| panic!("no server called in with {memory_mb} MB"))
}

async fn table_of(world: &Weft, memory_mb: u64) -> RoutingTable {
    table_for(world, &of(world, memory_mb)).await
}

/// Asked for with the server's own key, as its agent does.
async fn table_for(world: &Weft, server: &str) -> RoutingTable {
    let path = format!("/v1/agent/routes?server={server}");
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let id = weft_domain::ServerId::parse(server).unwrap();
    let key = ServerKeys { auth: state.server_keys.as_ref() }.issue(&TeamId::first(), &id);
    serde_json::from_str(&agent_call_with(world, key, "GET", path, None).await).unwrap()
}

#[when(regex = r"^the (\d+) MB server asks for its routing table$")]
async fn asks_for_its_table(world: &mut Weft, memory_mb: u64) {
    world.routing_table = Some(Box::new(table_of(world, memory_mb).await));
}

#[then(regex = r"^it carries the edge address (\S+)$")]
fn it_carries(world: &mut Weft, address: String) {
    let table = world.routing_table.as_ref().expect("no server asked for its routing table");
    assert_eq!(table.edge.as_ref().map(|role| role.address.to_string()), Some(address), "{table:?}");
}

#[then("it carries no edge address")]
fn it_carries_none(world: &mut Weft) {
    let table = world.routing_table.as_ref().expect("no server asked for its routing table");
    assert_eq!(table.edge, None);
}

#[then(regex = r"^it passes (\S+) to (\S+)$")]
async fn it_passes(world: &mut Weft, host: String, to: String) {
    let host = super::hosts::scoped_host(world, &host).await;
    passes(world, &EdgePass::to(host, to.parse().unwrap()));
}

/// Spread as the autoscaler spreads a busy production, and made serving as the spread's agent reports it running.
#[given(regex = r"^shop's production serves on the (\d+) MB server too$")]
async fn serves_on_too(world: &mut Weft, memory_mb: u64) {
    let server = of(world, memory_mb);
    super::spreads::spread_to(world, &server).await;
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = super::spreads::shop(world).await;
    let id = weft_domain::ServerId::parse(&server).unwrap();
    let served = state.servers.advance_spread(&project, &id, weft_domain::SpreadEvent::Serve).await.unwrap();
    assert!(served, "shop's spread to {server} did not start serving");
    state.changes.announce(Some(&TeamId::first())).await;
}

/// Spread as the autoscaler spreads a busy production, its agent not yet saying it runs there.
#[given(regex = r"^shop's production starts on the (\d+) MB server too$")]
async fn starts_on_too(world: &mut Weft, memory_mb: u64) {
    let server = of(world, memory_mb);
    super::spreads::spread_to(world, &server).await;
}

/// The spread on the server made serving, as its agent reports it running, then ended as the autoscaler ends it.
#[when(regex = r"^shop's production serves on the (\d+) MB server, and then leaves it$")]
async fn serves_then_leaves(world: &mut Weft, memory_mb: u64) {
    let id = weft_domain::ServerId::parse(&of(world, memory_mb)).unwrap();
    let project = super::spreads::shop(world).await;
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    for event in [weft_domain::SpreadEvent::Serve, weft_domain::SpreadEvent::End] {
        let moved = state.servers.advance_spread(&project, &id, event).await.unwrap();
        assert!(moved, "shop's spread to {id} did not take {event:?}");
    }
    state.changes.announce(Some(&TeamId::first())).await;
}

#[then(regex = r"^it passes (\S+) to (\S+), then (\S+), in turn$")]
async fn it_passes_in_turn(world: &mut Weft, host: String, to: String, then: String) {
    let host = super::hosts::scoped_host(world, &host).await;
    let pass = EdgePass { also: vec![then.parse().unwrap()], ..EdgePass::to(host, to.parse().unwrap()) };
    passes(world, &pass);
}

#[then(regex = r"^it passes (\S+) to (\S+), answering its own turn$")]
async fn it_passes_with_its_own_turn(world: &mut Weft, host: String, to: String) {
    let host = super::hosts::scoped_host(world, &host).await;
    passes(world, &EdgePass { here: true, ..EdgePass::to(host, to.parse().unwrap()) });
}

fn passes(world: &Weft, pass: &EdgePass) {
    let table = world.routing_table.as_ref().expect("no server asked for its routing table");
    let role = table.edge.as_ref().unwrap_or_else(|| panic!("not an edge server: {table:?}"));
    assert!(role.passes.contains(pass), "{pass:?} in {:?}", role.passes);
}

#[then(
    regex = r"^the (\d+) MB server's routing table believes the visitor's address from the (\d+) and (\d+) MB servers$"
)]
async fn believes_from(world: &mut Weft, memory_mb: u64, one: u64, two: u64) {
    let table = table_of(world, memory_mb).await;
    let from = [one, two].map(address_of);
    assert!(from.iter().all(|a| table.forwarders.contains(a)), "{from:?} in {:?}", table.forwarders);
    assert_eq!(table.edge, None, "the {memory_mb} MB server is not an edge server");
}

#[then(
    regex = r"^the (\d+) MB server's routing table knows the (\d+) and (\d+) MB servers' routers by their keys$"
)]
async fn knows_routers(world: &mut Weft, memory_mb: u64, one: u64, two: u64) {
    let table = table_of(world, memory_mb).await;
    for mb in [one, two] {
        let id = of(world, mb);
        let router = table.routers.iter().find(|router| router.id == id);
        let router = router.unwrap_or_else(|| panic!("{id} not in {:?}", table.routers));
        assert_eq!(router.router_key, router_key(mb), "{id}'s key");
    }
}

#[then(regex = r"^the (\d+) MB server's routing table says the edge address is at (no|the \d+ MB) server$")]
async fn says_where(world: &mut Weft, memory_mb: u64, whose: String) {
    let at = whose.split(' ').nth(1).map(|mb| of(world, mb.parse().unwrap()));
    let said = table_of(world, memory_mb).await.edge_at.expect("edge mode is on");
    assert_eq!(said.server, at);
}

/// The key the server that calls in with `memory_mb` says its router proves itself with.
fn router_key(memory_mb: u64) -> String {
    format!("ed25519:{:064x}", memory_mb)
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
    made(world, &list, WORKS).await;
}

#[when(regex = r"^another server Weft made in hetzner calls in with (\d+) MB$")]
async fn another_made_and_called_in(world: &mut Weft, memory_mb: u64) {
    made(world, &memory_mb.to_string(), WORKS).await;
}

#[when(
    regex = r"^another server Weft made in hetzner calls in with (\d+) MB and cannot fetch its routing table$"
)]
async fn another_without_a_table(world: &mut Weft, memory_mb: u64) {
    made(world, &memory_mb.to_string(), Says { fetches: false, ..WORKS }).await;
}

/// Agents that take spreads (decision 0178).
#[given(regex = r"^the servers Weft made in hetzner have called in with (.+) MB, taking spreads$")]
async fn made_taking_spreads(world: &mut Weft, list: String) {
    made(world, &list, Says { spreads: true, ..WORKS }).await;
}

async fn made(world: &mut Weft, list: &str, says: Says) {
    for memory_mb in sizes(list) {
        let command = "weft servers create hetzner";
        let outcome = weft(world, command, TOKEN).await;
        assert_eq!(outcome.code, 0, "{outcome:?}");
        world.history.push((command.to_owned(), outcome));
        let id = super::clouds::created(world);
        world.other_servers.push((id.clone(), memory_mb));
        world.routers_answering.insert(address_of(memory_mb));
        if !says.fetches {
            world.without_a_table.insert(id.clone());
        }
        call_in(world, &id, memory_mb, says).await;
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
    call_in(world, &of(world, memory_mb), memory_mb, Says { edge_ready: false, ..WORKS }).await;
}

#[when(regex = r"^the (\d+) MB server's agent says its router is down$")]
async fn router_down(world: &mut Weft, memory_mb: u64) {
    call_in(world, &of(world, memory_mb), memory_mb, Says { router_down: true, ..WORKS }).await;
}

#[when(regex = r"^the (\d+) MB server's agent calls in$")]
async fn calls_in(world: &mut Weft, memory_mb: u64) {
    call_in(world, &of(world, memory_mb), memory_mb, WORKS).await;
}

/// So long on the control plane's clock, in which every other server Weft made calls in.
#[when(regex = r"^the (\d+) MB server's agent stops calling for (two|three) minutes$")]
async fn stops_calling(world: &mut Weft, memory_mb: u64, minutes: String) {
    let quiet = Duration::from_secs(if minutes == "two" { 120 } else { 180 });
    world.clock.as_ref().expect("the control plane is not running").advance(quiet);
    let others: Vec<(String, u64)> =
        world.other_servers.iter().filter(|(_, mb)| *mb != memory_mb).cloned().collect();
    for (id, mb) in others {
        call_in(world, &id, mb, WORKS).await;
    }
}

/// Two minutes in which neither calls nor answers, and every other server Weft made calls in.
#[when(regex = r"^the (\d+) and (\d+) MB servers stop$")]
async fn two_stop(world: &mut Weft, one: u64, two: u64) {
    world.clock.as_ref().expect("the control plane is not running").advance(Duration::from_secs(120));
    for memory_mb in [one, two] {
        router_does_not_answer(world, memory_mb);
    }
    for (id, mb) in world.other_servers.iter().filter(|(_, mb)| ![one, two].contains(mb)) {
        call_in(world, id, *mb, WORKS).await;
    }
}

/// As when the control plane is what no agent can reach: the servers go on serving.
#[when("no server's agent calls for ten minutes")]
fn nobody_calls(world: &mut Weft) {
    world.clock.as_ref().expect("the control plane is not running").advance(Duration::from_secs(600));
}

/// The server itself has stopped, not its agent alone.
#[when(regex = r"^the (\d+) MB server's router does not answer either$")]
fn router_does_not_answer(world: &mut Weft, memory_mb: u64) {
    assert!(world.routers_answering.remove(&address_of(memory_mb)), "it answered nothing before");
}

#[when(regex = r"^I destroy the (\d+) MB server$")]
async fn i_destroy(world: &mut Weft, memory_mb: u64) {
    let server = of(world, memory_mb);
    world.last = Some(weft(world, &format!("weft servers destroy {server}"), TOKEN).await);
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
    let probe = super::failover::scenario_routers(world);
    for (whose, outcome) in weft_control_plane::edge::edge_every_team(state, &probe, STARTED).await {
        outcome.unwrap_or_else(|error| panic!("{whose:?}'s edge: {error}"));
    }
}

/// The same pass while the cloud does not answer when it is asked to move the address.
#[when("Weft looks at the edge, and the cloud does not answer when it is asked to move the address")]
async fn the_cloud_does_not_answer(world: &mut Weft) {
    let cloud = world.cloud.as_ref().expect("no cloud");
    cloud.fail_routing(Some(ProviderError::Unavailable("the request timed out".to_owned())));
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let probe = super::failover::scenario_routers(world);
    let looked = weft_control_plane::edge::edge_every_team(state, &probe, STARTED).await;
    assert!(looked.iter().any(|(_, outcome)| outcome.is_err()), "it was not asked: {looked:?}");
    cloud.fail_routing(None);
}

#[then(regex = r#"^it prints "(.+)", each server by its id$"#)]
async fn it_prints(world: &mut Weft, text: String) {
    let text = super::hosts::scoped_text(world, &text).await;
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
    let to = made
        .into_iter()
        .find(|m| m.machine.as_ref().map(|id| id.as_str()) == routed.as_deref())
        .map(|m| m.id.to_string());
    assert_eq!(to, Some(of(world, memory_mb)), "{address} is routed to machine {routed:?}");
}

#[then("the cloud holds no edge address of Weft's")]
fn holds_no_address(world: &mut Weft) {
    let cloud = world.cloud.as_ref().expect("no cloud");
    assert!(cloud.addresses().is_empty(), "{:?}", cloud.addresses());
}
