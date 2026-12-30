//! What the apps of a team serve that has a build of every kind, beside another team that has the same. The same world is
//! made on Postgres in `database_trips_routes_tests`, where one statement reads what the stores in memory are asked for one
//! by one (decision 0265).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;

use axum::Router;
use axum::http::Method;
use serde_json::{Value, json};
use weft_adapter_postgres::RoutingServing;
use weft_domain::marketplace::{
    BackupKey, MarketplaceBackupConfig, MarketplaceName, MarketplaceService, NewWork, ServiceChange,
};
use weft_domain::{
    AgentReport, Awake, BackupId, BucketPlace, EnvTarget, ProjectId, ProjectSlug, Removed, RevisionId,
    ServerApp, ServerApps, ServerTls, ServiceWorkId, SpreadEvent, production_host, project_scope,
};
use weft_ports::{
    AppStateStore, Deletes, DeploymentStore, MarketplaceStore, NewLink, PublishedName, PublishedNameStore,
    ServerStore, SpreadStore,
};
use weft_testkit::marketplace_store::service;

use super::app_states::since;
use super::routing_places_teams_tests::{Placed, plane};
use super::server_list_teams_tests::{NOW, Team};
use super::tests::state;
use crate::routing_reads::ReadRouting;
use crate::routing_serving_reads::serving;
use crate::state::{AppState, InMemory, Stores};

const AT: &str = "95.217.0.1";

/// What no table may hold: a service's password, and the key of the bucket its backups go to.
const PASSWORD: &str = "pw-of-a-service";
const ACCESS_KEY: &str = "AKIAEXAMPLE";
const BUCKET_SECRET: &str = "secret-of-a-bucket";

/// A team as `Placed::of` makes it, whose apps serve all there is to serve:
/// - `shop`, whose production is on `home` and `more`, and both said that its live build runs there, has three branches:
///   `fix` was built twice, `idea` once, and `gone` was built twice and removed;
/// - `blog` was rolled back to the build before its newest;
/// - `docs` serves a promoted preview;
/// - `wiki`, which is taken down, has a production and a preview;
/// - `db` runs on `home`, linked to `shop` in both environments, to `inner` and to `wiki`, with a backup in hand; `cache` is
///   on `more`, linked to the production of `blog`; `old`, which ran on `home`, was deleted;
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
        served.has_the_rest().await;
        served
    }

    /// What no build decides.
    async fn has_the_rest(&self) {
        for server in ["home", "more"] {
            self.says_its_shop_runs(server).await;
        }
        self.has_services().await;
        self.publishes().await;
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

    async fn has_services(&self) {
        let Team { state, id: team, login, .. } = &self.placed.team;
        for (last, server) in [(1, "home"), (2, "more")] {
            let report = AgentReport {
                address: Some([203, 0, 113, last].into()),
                router_key: Some(format!("ed25519:{}", format!("{last:02x}").repeat(32))),
                takes_spreads: true,
                runs_services: true,
                ..AgentReport::new("0.3.0", Some(8_192))
            };
            let server = self.placed.team.server(server);
            assert!(state.servers.seen(&server, team, &report, NOW).await.unwrap());
        }
        let services = &*state.marketplace;
        let named = |name: &str| MarketplaceName::parse(name).unwrap();
        for (name, server) in [("db", "home"), ("cache", "more"), ("old", "home")] {
            let made = MarketplaceService {
                server: Some(self.placed.team.server(server)),
                memory_mb: Some(256),
                sealed_password: PASSWORD.into(),
                ..service(team.as_str(), name, &format!("svc_{login}_{name}"))
            };
            services.create(made).await.unwrap();
        }
        let both = BTreeSet::from(EnvTarget::ALL);
        let production = BTreeSet::from([EnvTarget::Production]);
        for (name, project, targets) in [
            ("db", "shop", &both),
            ("db", "inner", &both),
            ("db", "wiki", &both),
            ("cache", "blog", &production),
        ] {
            let (project, targets) = (self.id(project).await, targets.clone());
            let link = NewLink { project, targets, variables: Vec::new() };
            services.link(team, &named(name), link).await.unwrap().unwrap();
        }
        services.delete(team, &named("old"), Deletes::Any).await.unwrap().unwrap();

        let db = services.find(team, &named("db")).await.unwrap().unwrap();
        let (home, started) = (self.placed.team.server("home"), ServiceChange::Started { port: 20_001 });
        services.change(team, &db.id, &home, started).await.unwrap().unwrap();
        let place = BucketPlace::parse("https://s3.example.com", "auto", "backups", None).unwrap();
        let config = MarketplaceBackupConfig {
            service: db.id.clone(),
            team: team.clone(),
            place: place.clone(),
            key: BackupKey::Own { access_key: ACCESS_KEY.to_owned(), sealed_secret: BUCKET_SECRET.into() },
            schedule: None,
            connected_at: NOW,
        };
        services.set_backup_config(config).await.unwrap();
        let backup = db.new_backup(BackupId::parse(&format!("bak_{login}")).unwrap(), place, NOW);
        let (id, work) =
            (ServiceWorkId::parse(&format!("wrk_{login}")).unwrap(), NewWork::Backup(backup.into()));
        services.begin(team, &named("db"), id, work, NOW).await.unwrap().unwrap();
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

/// A table is read by every server of the team, and by whoever has one of them.
#[tokio::test]
async fn each_server_is_told_of_the_services_it_has_to_do_with_and_no_table_holds_a_secret() {
    let plane = plane(state());
    let octocat = Served::of(&plane, "octocat").await;
    let (shop, inner) = (octocat.id("shop").await, octocat.id("inner").await);
    let mut named = BTreeMap::new();
    for (server, table) in octocat.tables().await {
        let bytes = |secret: &str| format!("{:?}", secret.as_bytes()).replace(' ', "");
        for secret in [PASSWORD, ACCESS_KEY, BUCKET_SECRET] {
            assert!(!table.contains(secret) && !table.contains(&bytes(secret)), "{server}: {table}");
        }
        for word in ["POSTGRES", "password", "secret", "s3.example.com"] {
            assert!(!table.contains(word), "{word} in {server}: {table}");
        }
        let table: Value = serde_json::from_str(&table).unwrap();
        let Some(services) = table.get("services") else { continue };
        let ids = services["services"].as_array().into_iter().flatten();
        let ids: Vec<_> = ids.map(|one| one["id"].as_str().unwrap().replace("svc_octocat_", "")).collect();
        named.insert(server, (ids, services.clone()));
    }
    let ids: BTreeMap<_, _> =
        named.iter().map(|(server, (ids, _))| (server.as_str(), ids.join(" "))).collect();
    // `shop` spreads to `more`, and `blog` moved to `home`.
    assert_eq!(ids, BTreeMap::from([("home", "cache db".to_owned()), ("more", "cache db".to_owned())]));
    let links = |project: &ProjectId| {
        ["production", "preview"].map(|of| json!({"project": project.as_str(), "environment": of}))
    };
    let mut linked = [links(&shop), links(&inner)].concat();
    let mut said = named["home"].1["services"][1]["links"].as_array().unwrap().clone();
    let by = |link: &Value| link.to_string();
    linked.sort_by_key(by);
    said.sort_by_key(by);
    assert_eq!(said, linked, "not `wiki`, which is taken down");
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
