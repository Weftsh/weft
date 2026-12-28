//! The routing tables of a team that has an app in every place one can be, beside another team that has the same. The same
//! world is made on Postgres in `database_trips_routes_tests`, where one statement reads what the stores in memory are
//! asked for one by one (decision 0265).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use weft_adapter_fakes::ManualClock;
use weft_application::ServerKeys;
use weft_contracts::RoutingTable;
use weft_domain::abuse::{Takedown, TakenDownBy};
use weft_domain::{
    AgentReport, BuildEnd, CloudKind, CustomDomain, EdgeRecord, EnvTarget, MemoryFigure, MemoryFigures,
    MoveEvent, ProjectId, RevisionId, Standing, Wants,
};
use weft_ports::{AbuseStore, DomainStore, EdgeStore, EdgeWritten, FigureStore, ServerStore};

use super::router;
use super::routing_table::{table_for, tagged};
use super::server_list_teams_tests::{NOW, Team};
use super::session_tests::send;
use super::tests::{call, state};
use crate::state::{AppState, Stores};

/// The moves beside those of `Team::of`, which has one booked and one done: a project called as the phase it is in, on
/// its way between two servers of its own.
const PHASES: [(&str, &[MoveEvent]); 4] = [
    ("staged", &[MoveEvent::Stage]),
    ("switched", &[MoveEvent::Stage, MoveEvent::Switch]),
    ("started", &[MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start]),
    ("cancelled", &[MoveEvent::Stage, MoveEvent::Cancel]),
];

/// `state` at `NOW`, and its router.
pub(super) fn plane<S: Stores>(mut state: AppState<S>) -> (AppState<S>, Router) {
    state.clock = Arc::new(ManualClock::at(NOW.as_millis()));
    (state.clone(), router(state))
}

/// A team as `servers.list` is tried with (`Team::of`), every project of it live, and with it:
/// - `shop`, whose live deploy was given 128 MB of the 512 set aside;
/// - a project in each of `PHASES`;
/// - `inner`, which is private, on `home`, and `wiki`, which is taken down, there too, with a domain;
/// - an edge at `home`, with `more` to stand by.
pub(super) struct Placed<'a, S: Stores> {
    pub(super) team: Team<'a, S>,
    pub(super) app: &'a Router,
}

impl<'a, S: Stores> Placed<'a, S> {
    pub(super) async fn of((state, app): &'a (AppState<S>, Router), login: &'a str) -> Self {
        let placed = Self { team: Team::of(state, app, login).await, app };
        let team = &placed.team;
        for project in ["docs", "blog"] {
            placed.deploys(project).await;
        }
        let live = placed.deploys("shop").await;
        placed.is_given_less(live).await;
        for (n, (phase, steps)) in (10..).step_by(2).zip(PHASES) {
            let (from, to) = (format!("{phase}-from"), format!("{phase}-to"));
            team.calls_in(&from, n, NOW).await;
            team.calls_in(&to, n + 1, NOW).await;
            let project = placed.adds(phase, &from).await;
            team.moves(&project, &from, &to, steps).await;
        }
        placed.adds("inner", "home").await;
        placed.ask(Method::PUT, "inner/access/private", json!({"private": "on"})).await;
        let wiki = placed.adds("wiki", "home").await;
        let domain = CustomDomain::parse(&format!("{login}-wiki.example"), &[]).unwrap();
        state.custom_domains.add(&wiki, &domain).await.unwrap();
        let (by, reason) = (TakenDownBy::Operator, "Phishing".to_owned());
        state.reports.take_down(&Takedown { project: wiki, by, reason, at: NOW }).await.unwrap();
        placed.has_an_edge().await;
        placed
    }

    pub(super) async fn ask(&self, method: Method, path: &str, body: Value) -> Value {
        let path = format!("/v1/projects/{}", self.team.called(path));
        let (status, said) = call(self.app, method, &path, Some(body), Some(&self.team.token)).await;
        assert!(status.is_success() && status != StatusCode::NO_CONTENT, "{path}: {said}");
        said
    }

    /// The deployment of `project` that is live now.
    pub(super) async fn deploys(&self, project: &str) -> RevisionId {
        self.builds(project, "deployments", json!({})).await
    }

    /// The deployment that asking `project`'s `path` for one with `body` started, built.
    pub(super) async fn builds(&self, project: &str, path: &str, body: Value) -> RevisionId {
        let started = self.ask(Method::POST, &format!("{project}/{path}"), body).await;
        let built = RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
        let (of, end) = (self.id(project).await, BuildEnd::Ready);
        let deployments = self.team.state.deployments();
        deployments.finish(&of, &built, end, Vec::new(), None, None).await.unwrap();
        built
    }

    /// What `GET /v1/agent/routes` answers each of the team's servers that was not removed, by its name.
    pub(super) async fn answers(&self) -> BTreeMap<String, String> {
        let Team { state, id, .. } = &self.team;
        let mut answers = BTreeMap::new();
        let servers = state.servers.list(id).await.unwrap();
        for server in servers.into_iter().filter(|server| server.standing != Standing::Retired) {
            let key = ServerKeys { auth: state.server_keys.as_ref() }.issue(id, &server.id);
            let headers = [(header::AUTHORIZATION, &*format!("Bearer {key}"))];
            let path = format!("/v1/agent/routes?server={}", server.id);
            let sent = send(self.app, Method::GET, &path, &headers, None).await;
            assert_eq!(sent.status, StatusCode::OK, "{path}");
            let name = server.id.as_str().split('_').next_back().unwrap().to_owned();
            answers.insert(name, String::from_utf8(sent.body).unwrap());
        }
        answers
    }

    pub(super) async fn id(&self, project: &str) -> ProjectId {
        self.team.state.projects().get(&self.team.id, &self.team.called(project)).await.unwrap().id
    }

    /// A new project, live on `server`.
    async fn adds(&self, project: &str, server: &str) -> ProjectId {
        let id = self.team.project(self.app, project).await;
        self.team.place(&id, EnvTarget::Production, server).await;
        self.deploys(project).await;
        id
    }

    async fn is_given_less(&self, deploy: RevisionId) {
        let (servers, server) = (&self.team.state.servers, self.team.server("home"));
        let home = AgentReport {
            address: Some([203, 0, 113, 1].into()),
            takes_spreads: true,
            takes_memory: true,
            ..AgentReport::new("0.3.0", Some(8_192))
        };
        assert!(servers.seen(&server, &self.team.id, &home, NOW).await.unwrap());
        let project = self.id("shop").await;
        let figures =
            MemoryFigures { production: MemoryFigure::parse("128").unwrap(), ..MemoryFigures::default() };
        let environment = EnvTarget::Production;
        let wants = Wants { project, environment, server, deploy, made_at: NOW, figures };
        assert_eq!(
            servers.hand_memory(&wants, &|_| None).await.unwrap().map(|handed| handed.memory_mb),
            Ok(128)
        );
    }

    async fn has_an_edge(&self) {
        let [holder, standby] = ["home", "more"].map(|server| self.team.server(server));
        let edge = EdgeRecord {
            team: self.team.id.clone(),
            cloud: CloudKind::Hetzner,
            address_id: "1".to_owned(),
            address: "198.51.100.9".parse().unwrap(),
            region: None,
            routes: [holder.clone(), standby.clone()].into(),
            read_at: Some(holder.clone()),
            holder: Some(holder),
            standby: Some(standby),
            revision: 1,
            since: NOW,
            ending: None,
            names_left: None,
        };
        let written = self.team.state.servers.start_edge(&edge).await.unwrap();
        assert!(matches!(written, EdgeWritten::Done(_)), "{written:?}");
    }

    /// The table of each of the team's servers, by its name.
    pub(super) async fn read(&self) -> BTreeMap<String, RoutingTable> {
        let Team { state, id, .. } = &self.team;
        let mut tables = BTreeMap::new();
        for server in state.servers.list(id).await.unwrap() {
            let name = server.id.as_str().split('_').next_back().unwrap().to_owned();
            tables.insert(name, table_for(state, id, Some(&server.id)).await.ok().unwrap());
        }
        tables
    }

    /// The same, as each is sent.
    pub(super) async fn tables(&self) -> BTreeMap<String, String> {
        let sent = |table: &RoutingTable| String::from_utf8(tagged(self.team.state, table).0).unwrap();
        self.read().await.iter().map(|(server, table)| (server.clone(), sent(table))).collect()
    }
}

/// The parts in moves that the routes of `table` say its server has.
fn parts(table: &RoutingTable) -> BTreeSet<String> {
    let moving = table.routes.iter().filter_map(|route| route.moving.as_ref());
    moving.map(|part| json!(part)["part"].as_str().unwrap().to_owned()).collect()
}

#[tokio::test]
async fn each_of_two_teams_has_its_own_apps_alone_in_its_tables_wherever_they_are() {
    let plane = plane(state());
    let octocat = Placed::of(&plane, "octocat").await;
    let alone = octocat.tables().await;
    let hubot = Placed::of(&plane, "hubot").await;
    let ours = octocat.tables().await;
    assert_eq!(ours, alone, "as before the other team had anything");
    for (server, table) in &ours {
        assert!(!table.contains("hubot") && !table.contains("wiki"), "{server}: {table}");
    }
    for (server, table) in &hubot.tables().await {
        assert!(!table.contains("octocat"), "{server}: {table}");
    }

    let tables = octocat.read().await;
    let moving =
        tables.iter().flat_map(|(server, table)| parts(table).into_iter().map(move |p| (&**server, p)));
    let expected = [
        ("next", "arriving"),
        ("quiet", "forwarding"),
        ("staged-from", "leaving"),
        ("staged-to", "arriving"),
        ("started-from", "forwarding"),
        ("switched-from", "forwarding"),
        ("switched-to", "arrived"),
    ];
    assert_eq!(moving.collect::<Vec<_>>(), expected.map(|(server, part)| (server, part.to_owned())));
    let [home, more, quiet] = ["home", "more", "quiet"].map(|server| &tables[server]);
    let passes = |table: &RoutingTable| table.edge.as_ref().is_some_and(|edge| !edge.passes.is_empty());
    assert!(passes(home) && passes(more), "the edge's address and the one that stands by");
    assert!(more.routes.iter().any(|route| route.spread_from.is_some()), "shop's spread");
    let held = |mb: u64| home.routes.iter().any(|route| route.memory_mb.is_some_and(|of| of.get() == mb));
    assert!(held(128) && held(512), "shop to its live deploy's figure, and the rest to what is set aside");
    assert!(quiet.routes.iter().any(|route| route.host == "octocat.example"), "the domain that points there");
    assert!(home.private.iter().any(|route| route.host.contains("inner")), "the private project");
}
