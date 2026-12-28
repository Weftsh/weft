//! A stopped project in the tables of a team that has an app in every place one can be (`Placed`), held to `TableOf` in
//! `specs/tla/ProjectStop.tla`: it runs nowhere, whatever is live, and every server is told of its stop.

use std::collections::BTreeMap;
use std::net::IpAddr;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_contracts::{RouteMove, RoutingTable, StoppedProject};
use weft_domain::ProjectId;
use weft_ports::{ProjectStore, ServerStore};

use super::super::routing_places_teams_tests::{Placed, plane};
use super::super::tests::{call, state};
use crate::fixtures::stop;
use crate::state::InMemory;

type Tables = BTreeMap<String, RoutingTable>;

impl Placed<'_, InMemory> {
    /// Puts `shop`, the private `inner` and `docs` in one network, and gives `shop` a domain and a preview of `login`.
    async fn has_calls_a_domain_and_a_preview(&self) {
        let ask = async |path: &str, body: Value| {
            let (status, said) = call(self.app, Method::POST, path, Some(body), Some(&self.team.token)).await;
            assert!(status == StatusCode::OK || status == StatusCode::CREATED, "{path}: {said}");
        };
        ask("/v1/networks", json!({"name": "net"})).await;
        for project in ["shop", "inner", "docs"] {
            ask("/v1/networks/net/projects", json!({"project": self.team.called(project)})).await;
        }
        let domain = format!("www.{}-shop.example", self.team.login);
        self.ask(Method::POST, "shop/domains", json!({"domain": domain})).await;
        self.builds("shop", "deployments", json!({"branch": "login"})).await;
    }

    async fn stops(&self, project: &str) -> ProjectId {
        let id = self.id(project).await;
        stop(self.team.state, &self.team.state.projects.by_id(&id).await.unwrap().unwrap()).await;
        id
    }

    async fn starts(&self, project: &ProjectId) {
        assert!(self.team.state.projects.start(project).await.unwrap());
    }
}

/// `running`, a server's table while `project` ran, as it is once that is stopped, but for the servers it names to
/// trade visitors and calls with: it names no other than before, and those are `stopped`'s own.
fn without(running: &RoutingTable, project: &ProjectId, stopped: &RoutingTable) -> RoutingTable {
    let mut table = running.clone();
    let its = |id: &str| id == project.as_str();
    let served = |moving: &Option<RouteMove>| !matches!(moving, Some(RouteMove::Arriving { .. }));
    let hosts = table.routes.iter().filter(|route| its(&route.project) && served(&route.moving));
    let id = project.to_string();
    let mut told =
        StoppedProject { project: id, number: 2, hosts: vec![], challenges: vec![], starts_with: None };
    hosts.cloned().for_each(|route| told.keep(route));
    table.stopped = vec![told];
    table.routes.retain(|route| !its(&route.project));
    table.private.retain(|route| !its(&route.project));
    table.names.remove(project.as_str());
    assert!(stopped.routers.iter().all(|router| table.routers.contains(router)));
    table.routers.clone_from(&stopped.routers);
    if let (Some(calls), Some(left)) = (&mut table.calls, &stopped.calls) {
        calls.apps.retain(|app| !its(&app.project));
        assert!(left.servers.iter().all(|server| calls.servers.contains(server)));
        calls.servers.clone_from(&left.servers);
    }
    table
}

/// The hosts each server is told of for the one stopped project, by the server's name.
fn hosts(tables: &Tables) -> BTreeMap<&str, Vec<&str>> {
    let of = |table: &RoutingTable| table.stopped.len();
    assert!(tables.values().all(|table| of(table) == 1), "every server is told");
    let told = tables.iter().map(|(server, table)| {
        (server.as_str(), table.stopped[0].hosts.iter().map(String::as_str).collect())
    });
    told.collect()
}

/// Whether anything of `project` is routed in any of `tables`.
fn routed(tables: &Tables, project: &ProjectId) -> bool {
    tables.values().any(|table| {
        let calls = table.calls.iter().flat_map(|calls| &calls.apps).map(|app| &app.project);
        table.every_route().map(|route| &route.project).chain(calls).any(|of| of == project.as_str())
    })
}

#[tokio::test]
async fn a_stopped_project_leaves_every_table_and_nothing_else_of_any_changes() {
    let plane = plane(state());
    let octocat = Placed::of(&plane, "octocat").await;
    octocat.has_calls_a_domain_and_a_preview().await;
    let hubot = Placed::of(&plane, "hubot").await;
    let (running, theirs) = (octocat.read().await, hubot.read().await);
    assert!(running.values().all(|table| table.stopped.is_empty()));
    for project in ["shop", "docs", "blog", "staged", "switched", "started", "cancelled", "inner"] {
        let id = octocat.stops(project).await;
        assert!(routed(&running, &id), "{project} ran");
        let stopped = octocat.read().await;
        assert!(!routed(&stopped, &id), "{project}");
        for (server, table) in &stopped {
            assert_eq!(table, &without(&running[server], &id, table), "{project} on {server}");
        }
        assert_eq!(hubot.read().await, theirs, "another team's");
        octocat.starts(&id).await;
        assert_eq!(octocat.read().await, running, "{project} started again");
    }
}

#[tokio::test]
async fn each_server_is_told_the_hosts_it_would_serve_and_one_with_none_of_its_apps_is_told_none() {
    let plane = plane(state());
    let octocat = Placed::of(&plane, "octocat").await;
    octocat.has_calls_a_domain_and_a_preview().await;

    let shop = octocat.stops("shop").await;
    let tables = octocat.read().await;
    let told = hosts(&tables);
    let has = |server: &str, part: &str| told[server].iter().any(|host| host.contains(part));
    for server in ["home", "more"] {
        assert!(has(server, "octocat-shop-") && has(server, "www.octocat-shop.example"), "{told:?}");
    }
    assert!(has("more", "login") && !has("home", "login"), "the preview is on more alone: {told:?}");
    assert_eq!(told["full"], [""; 0]);
    octocat.starts(&shop).await;

    // `docs` is still on its way to `next`, and `blog` moved off `quiet`, which its domain still leads to.
    let docs = octocat.stops("docs").await;
    let tables = octocat.read().await;
    assert!(hosts(&tables)["next"].is_empty() && !hosts(&tables)["home"].is_empty(), "{:?}", hosts(&tables));
    octocat.starts(&docs).await;
    let blog = octocat.stops("blog").await;
    assert_eq!(hosts(&octocat.read().await)["quiet"], ["octocat.example"]);
    octocat.starts(&blog).await;

    octocat.stops("inner").await;
    let tables = octocat.read().await;
    assert!(hosts(&tables).values().all(Vec::is_empty), "a private one has no visitors");
}

/// By host, the servers that a router passes an authority's challenge on to, and those it takes one from.
type Challenges = BTreeMap<String, [Vec<IpAddr>; 2]>;

fn passes_to(moving: Option<&RouteMove>, servers: Vec<IpAddr>) -> Vec<IpAddr> {
    if let Some(RouteMove::Forwarding { to, .. }) = moving { vec![*to] } else { servers }
}

/// What `table` says of the challenges for `project`'s hosts by its routes, while it runs.
fn by_routes(table: &RoutingTable, project: &ProjectId) -> Challenges {
    let its = table.routes.iter().filter(|route| route.project == project.as_str());
    let said = its.map(|route| {
        let servers = route.servers.iter().map(|server| server.address).collect();
        let from = table.challenges_passed_by(route).collect();
        (route.host.clone(), [passes_to(route.moving.as_ref(), servers), from])
    });
    said.filter(|(_, [to, from])| !to.is_empty() || !from.is_empty()).collect()
}

/// The same of the one stopped project of `table`.
fn by_stop(table: &RoutingTable) -> Challenges {
    let said = table.stopped[0].challenged().map(|(host, of)| {
        let from = table.stopped_challenges_passed_by(of).collect();
        (host.to_owned(), [passes_to(of.moving.as_ref(), of.servers.clone()), from])
    });
    said.collect()
}

/// A moved app's names stay as they are, so an authority asks the same servers as before
/// (`specs/tla/MovedCertificates.md`). A spread's stay only until it has ended and left: here no turn has ended it yet.
#[tokio::test]
async fn every_server_passes_a_stopped_apps_challenges_where_it_passed_them_while_the_app_ran() {
    let plane = plane(state());
    let octocat = Placed::of(&plane, "octocat").await;
    octocat.has_calls_a_domain_and_a_preview().await;
    let running = octocat.read().await;
    let servers = octocat.team.state.servers.list(&octocat.team.id).await.unwrap();
    let at = |name: &str| {
        let id = octocat.team.server(name);
        servers.iter().find(|server| server.id == id).unwrap().address.unwrap()
    };
    // `shop` spreads over two servers, and the others moved: `blog` long ago, but for a domain left at the old address.
    let passed = [
        ("shop", vec![("home", "more"), ("more", "home")]),
        ("blog", vec![("quiet", "home")]),
        ("switched", vec![("switched-from", "switched-to")]),
        ("started", vec![("started-from", "started-to")]),
    ];
    for (project, passes) in passed {
        let id = octocat.stops(project).await;
        let stopped = octocat.read().await;
        for (server, table) in &stopped {
            assert_eq!(by_stop(table), by_routes(&running[server], &id), "{project} on {server}");
        }
        for (from, to) in passes {
            let told = by_stop(&stopped[from]);
            assert!(told.values().any(|[on, _]| on == &[at(to)]), "{project}, {from} to {to}: {told:?}");
        }
        octocat.starts(&id).await;
    }

    octocat.stops("inner").await;
    let told = octocat.read().await;
    assert!(told.values().all(|table| by_stop(table).is_empty()), "a private one has no visitors: {told:?}");
}

#[tokio::test]
async fn an_edge_server_still_passes_the_visitors_of_a_stopped_app_on_to_its_own_server() {
    let plane = plane(state());
    let octocat = Placed::of(&plane, "octocat").await;
    octocat.stops("cancelled").await;
    let tables = octocat.read().await;
    let told = hosts(&tables);
    let own = &told["cancelled-from"];
    assert!(!own.is_empty() && told["home"].is_empty(), "{told:?}");
    let servers = octocat.team.state.servers.list(&octocat.team.id).await.unwrap();
    let runs_it = octocat.team.server("cancelled-from");
    let at = servers.iter().find(|server| server.id == runs_it).unwrap().address;
    let passes = &tables["home"].edge.as_ref().unwrap().passes;
    for host in own {
        let pass = passes.iter().find(|pass| pass.host == *host).unwrap();
        assert_eq!(Some(pass.to), at, "{host}");
    }
}

#[tokio::test]
async fn what_goes_live_meanwhile_is_routed_nowhere_and_the_deploy_that_is_to_start_it_is_told() {
    let plane = plane(state());
    let octocat = Placed::of(&plane, "octocat").await;
    let (older, newer) = (octocat.deploys("shop").await, octocat.deploys("shop").await);
    let shop = octocat.stops("shop").await;
    let state = octocat.team.state;
    state.deployments().promote(&shop, &older).await.unwrap();
    assert!(state.projects.starts_with(&shop, &newer, 2, None).await.unwrap());
    let tables = octocat.read().await;
    assert!(!routed(&tables, &shop));
    for (server, table) in &tables {
        assert_eq!(table.stopped[0].starts_with.as_deref(), Some(newer.as_str()), "{server}");
    }
    octocat.starts(&shop).await;
    let tables = octocat.read().await;
    assert!(tables["home"].routes.iter().any(|route| route.revision == older.as_str()), "it did go live");
}

#[tokio::test]
async fn a_project_that_is_taken_down_too_is_as_taken_down() {
    let plane = plane(state());
    let octocat = Placed::of(&plane, "octocat").await;
    let down = octocat.read().await;
    octocat.stops("wiki").await;
    assert_eq!(octocat.read().await, down);
}
