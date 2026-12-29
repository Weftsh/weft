//! What the apps of a team serve that has a build of every kind, beside another team that has the same. The same world is
//! made on Postgres in `database_trips_routes_tests`, where one statement reads what the stores in memory are asked for one
//! by one (decision 0265).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;

use axum::Router;
use axum::http::Method;
use serde_json::{Value, json};
use weft_adapter_postgres::RoutingServing;
use weft_domain::{
    Awake, ProjectId, ProjectSlug, Removed, RevisionId, ServerApp, ServerApps, ServerTls, SpreadEvent,
    production_host, project_scope,
};
use weft_ports::{AppStateStore, DeploymentStore, PublishedName, PublishedNameStore, SpreadStore};

use super::app_states::since;
use super::routing_places_teams_tests::{Placed, plane};
use super::server_list_teams_tests::{NOW, Team};
use super::tests::state;
use crate::routing_reads::ReadRouting;
use crate::routing_serving_reads::serving;
use crate::state::{AppState, InMemory, Stores};

const AT: &str = "95.217.0.1";

/// A team as `Placed::of` makes it, whose apps serve all there is to serve:
/// - `shop`, whose production is on `home` and `more`, and both said that its live build runs there, has three branches:
///   `fix` was built twice, `idea` once, and `gone` was built twice and removed;
/// - `blog` was rolled back to the build before its newest;
/// - `docs` serves a promoted preview;
/// - `wiki`, which is taken down, has a production and a preview;
/// - the names of `shop`, and what a pass left of the private `inner` and of `wiki`, are published.
pub(super) struct Served<'a, S: Stores> {
    placed: Placed<'a, S>,
    /// The builds of `shop`'s production and of its branches, and what `blog` and `docs` serve.
    live: BTreeMap<&'static str, RevisionId>,
    /// Those that no table may name: replaced on their branch, or removed.
    past: Vec<RevisionId>,
}

impl<'a, S: Stores> Served<'a, S> {
    pub(super) async fn of(plane: &'a (AppState<S>, Router), login: &'a str) -> Self {
        let placed = Placed::of(plane, login).await;
        let branch = |branch: &str| json!({"branch": branch});
        let shop = placed.deploys("shop").await;
        let mut past = vec![placed.builds("shop", "deployments", branch("fix")).await];
        let idea = placed.builds("shop", "deployments", branch("idea")).await;
        for _ in 0..2 {
            past.push(placed.builds("shop", "deployments", branch("gone")).await);
        }
        let fix = placed.builds("shop", "deployments", branch("fix")).await;
        let (of, removed) = (placed.id("shop").await, Removed { at: NOW, by: login.to_owned() });
        let gone = placed.team.state.deployments.remove_branch(&of, "gone", None, removed).await.unwrap();
        assert_eq!(gone.len(), 2, "both builds of it");

        let blog = placed.deploys("blog").await;
        placed.deploys("blog").await;
        placed.ask(Method::POST, "blog/rollback", json!({})).await;
        let preview =
            placed.builds("docs", "deployments", json!({"branch": "try", "commit": "a".repeat(40)})).await;
        let docs = placed.builds("docs", &format!("deployments/{preview}/promote"), json!({})).await;
        assert_ne!(docs, preview, "promoted, a preview is built again");

        let live =
            BTreeMap::from([("shop", shop), ("fix", fix), ("idea", idea), ("blog", blog), ("docs", docs)]);
        let served = Self { placed, live, past };
        for server in ["home", "more"] {
            served.says_its_shop_runs(server).await;
        }
        served.publishes().await;
        served
    }

    async fn says_its_shop_runs(&self, server: &str) {
        let app = ServerApp {
            project: self.id("shop").await,
            revision: self.live["shop"].to_string(),
            awake: Awake::Running,
            last_visit: None,
            freeze_after: None,
            stands_in_for: None,
            over_memory: None,
        };
        let (team, tls) = (&self.placed.team, ServerTls::default());
        let said = ServerApps { server: team.server(server), at: NOW, apps: vec![app], tls };
        team.state.app_states.record(&team.id, said).await.unwrap();
    }

    /// Records the names of `shop`, `inner` and `wiki` as published.
    async fn publishes(&self) {
        let Team { state, id: team, login, .. } = &self.placed.team;
        let mut names = BTreeSet::new();
        for table in self.tables().await.values() {
            let hosts = routes(table).into_iter().map(|route| route["host"].as_str().unwrap().to_owned());
            names.extend(hosts.filter(|host| ["shop", "inner"].iter().any(|of| host.contains(of))));
        }
        assert_eq!(names.len(), 6, "production and each branch, of shop three and of inner one: {names:?}");
        let (wiki, scope) = (&ProjectSlug::parse(&format!("{login}-wiki")).unwrap(), self.id("wiki").await);
        names.insert(production_host(wiki, &project_scope(&scope), &state.domains.platform));
        let addresses = BTreeSet::from([AT.parse().unwrap()]);
        let name = |name| PublishedName { name, team: team.clone(), addresses: addresses.clone() };
        let names: Vec<_> = names.into_iter().map(name).collect();
        state.servers.record_published(&names, &[]).await.unwrap();
    }

    async fn id(&self, project: &str) -> ProjectId {
        self.placed.id(project).await
    }

    /// What its projects serve, as its stores say it.
    pub(super) async fn read(&self) -> RoutingServing {
        let team = &self.placed.team;
        let mut read = S::routing_read(team.state, &team.id, since(NOW)).await.unwrap().serving;
        // Postgres forgets the word of a server as it is removed, and the store in memory does not: no table sends to one.
        read.words.retain(|word| word.server != team.server("gone"));
        read
    }

    /// What `GET /v1/agent/routes` answers each of its servers, by its name.
    pub(super) async fn tables(&self) -> BTreeMap<String, String> {
        self.placed.answers().await
    }
}

/// The routes of `table`, a private project's too.
fn routes(table: &str) -> Vec<Value> {
    let table: Value = serde_json::from_str(table).unwrap();
    let lists = ["routes", "private"].into_iter().filter_map(|list| table[list].as_array());
    lists.flatten().cloned().collect()
}

#[tokio::test]
async fn each_of_two_teams_serves_its_own_builds_alone() {
    let state = state();
    state.names_published.store(true, Ordering::Relaxed);
    let plane = plane(state);
    let octocat = Served::of(&plane, "octocat").await;
    let alone = octocat.tables().await;
    let hubot = Served::of(&plane, "hubot").await;
    let ours = octocat.tables().await;
    assert_eq!(ours, alone, "as before the other team had anything");
    let read = format!("{:?}", octocat.read().await);
    assert!(read.contains("octocat") && !read.contains("hubot"), "{read}");
    for id in hubot.live.values() {
        assert!(!read.contains(&format!("\"{id}\"")), "{id}: {read}");
    }
    for table in hubot.tables().await.values() {
        assert!(!table.contains("octocat"), "{table}");
    }

    let shop = octocat.id("shop").await;
    let (mut served, mut published) = (BTreeSet::new(), BTreeSet::new());
    for (server, table) in &ours {
        assert!(!table.contains("wiki"), "{server}: {table}");
        for route in routes(table) {
            served.insert(route["revision"].as_str().unwrap().to_owned());
            if route.get("published").is_some() {
                assert_eq!((&route["project"], &route["published"]), (&json!(shop.as_str()), &json!([AT])));
                published.insert(route["host"].as_str().unwrap().to_owned());
            }
        }
    }
    assert_eq!(published.len(), 4, "shop's production and its three branches: {published:?}");
    for (what, build) in &octocat.live {
        assert!(served.contains(build.as_str()), "{what}: {build} in {served:?}");
    }
    for build in &octocat.past {
        assert!(!served.contains(build.as_str()), "{build} in {served:?}");
    }
    let live = octocat.live["shop"].as_str();
    let runs = |server: &str| {
        let production = |route: &Value| route["environment"] == "production" && route["revision"] == live;
        let route = routes(&ours[server]).into_iter().find(production).unwrap();
        route["servers"][0].clone()
    };
    let (home, more) = (runs("home"), runs("more"));
    assert_eq!((&home["id"], &home["runs"]), (&json!("srv_octocat_more"), &json!([live])));
    assert_eq!((&more["id"], &more["runs"]), (&json!("srv_octocat_home"), &json!([live])));

    plane.0.names_published.store(false, Ordering::Relaxed);
    for (server, table) in octocat.tables().await {
        assert!(!table.contains("published"), "{server}: no publisher is configured: {table}");
    }
}

/// The last spread of a team may be over between two reads of the stores in memory. The table made of them holds the
/// spread still: with no word from its servers it would name the app's home as running nothing, and the spread's own
/// router could send no visitor there.
#[tokio::test]
async fn a_table_that_holds_a_spread_has_the_servers_words_though_the_spread_is_over_by_then() {
    let plane = plane(state());
    let octocat = Served::of(&plane, "octocat").await;
    let Team { state, id: team, .. } = &octocat.placed.team;
    let before = InMemory::routing_read(state, team, since(NOW)).await.unwrap();
    assert!(!before.places.spreads.is_empty() && !before.serving.words.is_empty(), "{before:?}");
    for spread in &before.places.spreads {
        let of = (&spread.project, &spread.server);
        state.servers.advance_spread(of.0, of.1, SpreadEvent::End).await.unwrap();
        state.servers.names_left(of.0, of.1, NOW).await.unwrap();
        state.servers.advance_spread(of.0, of.1, SpreadEvent::Gone).await.unwrap();
    }
    assert_eq!(state.servers.spreads_in(team).await.unwrap(), []);
    let after = serving(state, team, &before.places, since(NOW)).await.unwrap();
    assert_eq!(after.words, before.serving.words);
    let next = InMemory::routing_read(state, team, since(NOW)).await.unwrap();
    assert_eq!(next.serving.words, [], "the next table holds no spread, and needs none");
}
