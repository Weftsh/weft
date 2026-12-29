//! `placement.feature`: the real agent as one server, of a size the scenario gives, and another server played
//! through the agent API, as its agent would call it.

use cucumber::{given, then, when};
use weft_contracts::{AgentHello, Claimed, RoutingTable};
use weft_domain::{MemoryFigure, TeamId};
use weft_ports::ProjectStore;

use super::projects::weft;
use crate::world::{AGENT_TOKEN, TOKEN, Weft};

#[given(expr = "a server with {int} MB is connected")]
async fn a_server_of_a_size(world: &mut Weft, memory_mb: u64) {
    world.server_memory_mb = Some(memory_mb);
    super::builds::connect(world).await;
}

/// Through the store, so that it may be more than any server has, as once a larger one was removed: the command refuses it.
#[given(regex = r"^shop's production is set to (\d+) MB$")]
pub(super) async fn shops_production_is_set_to(world: &mut Weft, memory_mb: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let shop = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let production = MemoryFigure::parse(&memory_mb).unwrap();
    let mut set = |settings: &mut weft_ports::Settings| {
        settings.memory.production = production;
        true
    };
    state.projects.change_settings(&shop, &mut set).await.unwrap().expect("shop is a project");
}

/// One call to the control plane's agent API, as `server`'s agent makes it.
pub(super) async fn agent_call(
    world: &Weft,
    method: &'static str,
    path: String,
    body: Option<serde_json::Value>,
) -> String {
    agent_call_with(world, AGENT_TOKEN.to_owned(), method, path, body).await
}

/// The same, by an agent whose key is `key`: a server's own is refused once the server is retired, the operator's never.
pub(super) async fn agent_call_with(
    world: &Weft,
    key: String,
    method: &'static str,
    path: String,
    body: Option<serde_json::Value>,
) -> String {
    let url = format!("{}{path}", world.api.clone().expect("the control plane is not running"));
    tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let bearer = format!("Bearer {key}");
        let response = match body {
            Some(body) => agent.post(&url).header("Authorization", &bearer).send_json(body),
            None if method == "GET" => agent.get(&url).header("Authorization", &bearer).call(),
            None => unreachable!("every call here is a GET or has a body"),
        };
        let mut response = response.unwrap();
        assert_eq!(response.status().as_u16(), 200, "{url}");
        response.body_mut().read_to_string().unwrap()
    })
    .await
    .unwrap()
}

pub(super) async fn ask_for_work(world: &mut Weft, server: &str) -> Claimed {
    ask_as(world, server, false).await
}

/// `server`'s agent asks for work, as one that takes one-off commands when it `runs` them.
pub(super) async fn ask_as(world: &mut Weft, server: &str, runs: bool) -> Claimed {
    let hello = AgentHello { runs, ..hello_of(world, server) };
    let claimed = claim(world, hello).await;
    if let Some(job) = &claimed.job {
        world.given.insert(server.to_owned(), job.clone());
    }
    claimed
}

/// What `server`'s agent says of itself as it asks for work.
pub(super) fn hello_of(world: &Weft, server: &str) -> AgentHello {
    let memory_mb = world.other_servers.iter().find(|(id, _)| id == server).map(|(_, mb)| *mb);
    let cpus = world.processors.iter().find(|(id, _)| id == server).map(|(_, cpus)| *cpus);
    let arch = world.processor_kinds.iter().find(|(id, _)| id == server).map(|(_, kind)| kind.clone());
    AgentHello {
        server: server.into(),
        version: Some("0.1.0".into()),
        memory_mb,
        cpus,
        arch,
        address: None,
        folder: None,
        missing: Vec::new().into(),
        wait_seconds: None,
        routes: None,
        updates_itself: false,
        router_down: false,
        edge_ready: false,
        edge_address: None,
        went_back: None,
        apps_silent: None,
        moves: Vec::new().into(),
        runs: false,
        builds_ahead: world.build_servers.iter().any(|id| id == server),
        takes_folders: false,
        takes_memory: false,
        runs_services: false,
        spreads: false,
        plain_processes: false,
        router_key: None,
        bucket_away: None,
        router_version: None,
        routes_unread: None,
    }
}

pub(super) async fn claim(world: &Weft, hello: AgentHello) -> Claimed {
    let body =
        agent_call(world, "POST", "/v1/agent/claim".to_owned(), Some(serde_json::to_value(hello).unwrap()));
    serde_json::from_str(&body.await).unwrap()
}

/// One server's agent asks for work until there is none, and reports each build as made.
#[when("a server builds the deploys it is given")]
async fn builds_what_it_is_given(world: &mut Weft) {
    world.other_servers.push(("srv_1".to_owned(), 2048));
    while let Some(job) = ask_for_work(world, "srv_1").await.job {
        let done = serde_json::json!({"server": "srv_1", "succeeded": true});
        agent_call(world, "POST", format!("/v1/agent/jobs/{}/report", job.id), Some(done)).await;
    }
}

#[given(expr = "another server, {word}, with {int} MB calls in")]
async fn another_server_calls_in(world: &mut Weft, server: String, memory_mb: u64) {
    world.other_servers.push((server.clone(), memory_mb));
    let claimed = ask_for_work(world, &server).await;
    assert_eq!(claimed.job, None, "it calls in before there is anything for it");
}

/// It calls in and does nothing else, so a move booked onto it stays where it is.
#[given(expr = "{word}'s agent, which takes memory figures, has called in with {int} MB")]
async fn takes_figures_and_called_in(world: &mut Weft, server: String, memory_mb: u64) {
    world.other_servers.push((server.clone(), memory_mb));
    let hello = AgentHello { takes_memory: true, ..hello_of(world, &server) };
    assert_eq!(claim(world, hello).await.job, None, "it calls in before there is anything for it");
}

#[when(expr = "{word} asks for work")]
async fn asks_for_work(world: &mut Weft, server: String) {
    world.claimed = Some(ask_for_work(world, &server).await);
}

#[then(expr = "{word} is given the build of {word}")]
fn is_given_the_build_of(world: &mut Weft, _server: String, project: String) {
    let job = world.claimed.clone().and_then(|c| c.job).expect("it was given nothing");
    let weft_contracts::Work::Build { repo, .. } = &job.work else { panic!("a build") };
    assert_eq!(repo, &format!("acme/{project}"));
}

#[then(expr = "{word} is given nothing")]
fn is_given_nothing(world: &mut Weft, _server: String) {
    assert_eq!(world.claimed.clone().and_then(|c| c.job), None);
}

#[then(expr = "`weft servers list` shows {string} on {word}")]
async fn the_list_shows_an_app_on(world: &mut Weft, app: String, server: String) {
    let outcome = weft(world, "weft servers list", TOKEN).await;
    let lines: Vec<&str> = outcome.stdout.lines().collect();
    let at = lines.iter().position(|line| line.starts_with(&format!("{server} "))).expect(&outcome.stdout);
    // Its apps, then how many more fit and what it takes when it is labelled: `shop; room for ...; takes preview, prod`.
    let line = lines.get(at + 1).map(|line| line.trim()).unwrap_or_default();
    let apps = line.split("; ").next().unwrap_or_default();
    assert!(apps.split(", ").any(|placed| placed == app), "{}", outcome.stdout);
}

#[then(expr = "`weft servers list` shows {string} on no server")]
async fn the_list_shows_an_app_nowhere(world: &mut Weft, app: String) {
    let listed = weft(world, "weft servers list", TOKEN).await.stdout;
    let apps = |line: &str| line.trim().split("; ").next().unwrap_or_default().to_owned();
    assert!(!listed.lines().any(|line| apps(line).split(", ").any(|placed| placed == app)), "{listed}");
}

#[then(expr = "the server's routing table has no route for {string}")]
async fn the_routing_table_has_no_route_for(world: &mut Weft, host: String) {
    the_routes_for_send_nothing_to(world, "srv_1".to_owned(), host).await;
}

#[then(expr = "the routes for {word} send nothing to {word}")]
async fn the_routes_for_send_nothing_to(world: &mut Weft, server: String, host: String) {
    let host = super::hosts::scoped_host(world, &host).await;
    let body = agent_call(world, "GET", format!("/v1/agent/routes?server={server}"), None).await;
    let table: RoutingTable = serde_json::from_str(&body).unwrap();
    assert!(table.routes.iter().all(|route| route.host != host), "{body}");
}
