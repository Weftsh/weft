//! Two teams as large as each other in one database, for the count of trips (`database_trips_tests`): what one has must
//! not cost the other.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::Router;
use axum::http::{Method, header};
use serde_json::{Value, json};
use weft_adapter_fakes::{
    FakeBuckets, FakeCloud, FakeGitHub, ManualClock, MemoryCertificates, MemoryResolver, RecordingAnalytics,
    SequentialIds, TestSealer,
};
use weft_adapter_postgres::{PgStores, Shares};
use weft_application::ServerKeys;
use weft_domain::{
    AgentReport, BucketPlace, BuildEnd, CloudKind, CustomDomain, EnvTarget, Fullness, MinuteTotals,
    MoveEvent, Placement, RevisionId, ServerId, ServerLabel, Spread, SpreadEvent, SpreadPhase, TeamId,
    Timestamp, failover,
};
use weft_ports::{
    DomainStore, Ids, MINUTE_MS, MetricRow, MetricStore as _, ServerStore, SpreadStore as _, StorageStore,
};
use weft_reach::Trust;

use super::super::server_list_teams_tests::{OVER, moves};
use super::super::session_tests::{cookie, send, signed_in};
use super::super::{
    router,
    tests::{AGENT_TOKEN, TOKEN},
};
use crate::config::Config;
use crate::domain_checks::DomainChecking;
use crate::server_lines::ServerLines;
use crate::state::{AppState, Postgres};

pub(super) const HERE: &str = "http://cp.weft.test";
pub(super) const NOW: u64 = 1_000_000;

/// The project a call about one project asks for: it has a domain of its own, a production and a build that waits.
pub(super) const PROJECT: &str = "app-0";

/// A control plane on the database at `url`, set up as the hosted one is where that decides what a call reads: it checks
/// custom domains and publishes its names.
pub(super) async fn plane(url: &str) -> AppState<Postgres> {
    plane_sharing(url, Shares::default()).await
}

/// The same, its connections shared as `shares` says.
pub(super) async fn plane_sharing(url: &str, shares: Shares) -> AppState<Postgres> {
    plane_of(&PgStores::connect_sharing(url, shares).await.unwrap(), SequentialIds::default())
}

/// The same over `stores`, giving out `ids`.
pub(super) fn plane_of(stores: &PgStores, ids: impl Ids + 'static) -> AppState<Postgres> {
    let config = Config::from_env(|key| match key {
        "WEFT_TOKEN" => Some(TOKEN.to_owned()),
        "WEFT_AGENT_TOKEN" => Some(AGENT_TOKEN.to_owned()),
        "WEFT_PUBLIC_URL" => Some(HERE.to_owned()),
        _ => None,
    })
    .unwrap();
    let every = Postgres::every_store(stores);
    let state =
        AppState::new(every, ids, ManualClock::at(NOW), TestSealer::default(), &config, &Trust::default())
            .with_database(stores)
            .with_cloud(CloudKind::Hetzner, FakeCloud::for_token("provider-token"))
            .with_domain_checks(DomainChecking::new(
                MemoryResolver::default(),
                MemoryCertificates::default(),
                false,
            ));
    state.names_published.store(true, Ordering::Relaxed);
    state
}

/// `plane`, with what else the hosted one is set up with that adds a read to a server's calls: analytics, signing in
/// with GitHub, and its own log lines sent on. Its connections are shared as `shares` says.
pub(super) async fn hosted(url: &str, shares: Shares) -> AppState<Postgres> {
    as_hosted(plane_sharing(url, shares).await)
}

/// `plane`, set up further as `hosted` says.
pub(super) fn as_hosted(plane: AppState<Postgres>) -> AppState<Postgres> {
    plane
        .with_analytics(RecordingAnalytics::default())
        .with_github(Arc::new(FakeGitHub::default()))
        .with_server_lines(ServerLines::taken_from(tracing::Level::WARN).0)
}

/// What the agent of `octocat`'s `server` calls `state` with: that server's own key.
pub(super) fn key_of(state: &AppState<Postgres>, server: &str) -> String {
    let (team, server) = (TeamId::parse("team_octocat").unwrap(), ServerId::parse(server).unwrap());
    format!("Bearer {}", ServerKeys { auth: state.server_keys.as_ref() }.issue(&team, &server))
}

/// Fills the database with `octocat`'s team and another as large, each of `size` servers and `size` projects: the cookie
/// of the first team's member.
pub(super) async fn two_teams(state: &AppState<Postgres>, size: usize) -> String {
    let (ours, _) = tokio::join!(Team::of(state, "octocat", size), Team::of(state, "hubot", size));
    ours.jar
}

/// The same for ten teams, each of one server and one project.
pub(super) async fn ten_teams(state: &AppState<Postgres>) {
    for login in TEN {
        Team::of(state, login, 1).await;
    }
}

/// One more team of `size` projects, beside those there: `login`'s.
pub(super) async fn one_team(state: &AppState<Postgres>, login: &str, size: usize) {
    Team::of(state, login, size).await;
}

/// Whose the teams of `ten_teams` are.
pub(super) const TEN: [&str; 10] =
    ["octocat", "hubot", "ada", "grace", "linus", "edsger", "barbara", "donald", "frances", "ken"];

/// Books a move of each of `login`'s `size` productions to a server of its own, which no agent has begun on.
pub(super) async fn booked(state: &AppState<Postgres>, login: &str, size: usize) {
    let id = TeamId::parse(&format!("team_{login}")).unwrap();
    let jar = cookie(&signed_in(state, login).await);
    let team = Team { state, app: router(state.clone()), login, id, jar };
    for i in 0..size {
        let to = team.add_server(size + i).await;
        let project = state.projects().get(&team.id, &format!("app-{i}")).await.unwrap().id;
        let from = ServerId::parse(&format!("srv_{login}_{i}")).unwrap();
        moves(state, &team.id, &project, (&from, &to), Timestamp::from_millis(NOW), &[]).await;
    }
}

/// Leaves `octocat`'s account at its limit, with an empty server beside `size` that are three quarters full, and no app
/// that may go there: it takes no previews, and each production came from a folder, with no bucket to keep its build
/// (decision 0254).
pub(super) async fn at_its_limit(state: &AppState<Postgres>, size: usize) {
    let id = TeamId::parse("team_octocat").unwrap();
    let jar = cookie(&signed_in(state, "octocat").await);
    let team = Team { state, app: router(state.clone()), login: "octocat", id, jar };
    team.ask(Method::PUT, "clouds/hetzner/limit", Some(json!({"max_servers": "1"}))).await;
    team.ask(Method::POST, "clouds/hetzner/servers", None).await;
    team.add_server(size).await;
    assert!(StorageStore::disconnect(&*state.storage, &team.id).await.unwrap());
    let small = AgentReport { memory_mb: Some(1_024), ..report() };
    for i in 0..size {
        let server = ServerId::parse(&format!("srv_octocat_{i}")).unwrap();
        let now = Timestamp::from_millis(NOW);
        assert!(state.servers.seen(&server, &team.id, &small, now).await.unwrap());
        let project = state.projects().get(&team.id, &format!("app-{i}")).await.unwrap().id;
        let environment = EnvTarget::Preview;
        let previews = Placement { project, environment, server, memory_mb: 256, placed_at: now };
        assert_eq!(state.servers.place(previews.clone()).await.unwrap(), Some(previews));
    }
    let listed = team.ask(Method::GET, "clouds", None).await;
    let said = &listed[0]["stays"];
    assert!(said[1].as_str().is_some_and(|s| s.contains("was deployed from a folder")), "{listed}");
    assert!(said[2].as_str().is_some_and(|s| s.contains(" takes only production. ")), "{listed}");
}

/// Has the server of `octocat`'s `PROJECT` say what its fullest instance held in the minute it is.
pub(super) async fn measured(state: &AppState<Postgres>) {
    let id = state.projects().get(&TeamId::parse("team_octocat").unwrap(), PROJECT).await.unwrap().id;
    let revision = state.deployments().list(&id).await.unwrap().revisions.pop().unwrap().id.to_string();
    let fullest = Some(Fullness { used_mb: 84, limit_mb: 512 });
    let row = MetricRow {
        revision,
        server: "srv_octocat_0".to_owned(),
        minute: NOW - NOW % MINUTE_MS,
        totals: MinuteTotals { requests: 1, fullest, ..MinuteTotals::default() },
    };
    state.metrics.record(&id, vec![row], Timestamp::from_millis(NOW)).await.unwrap();
}

/// Moves each of `octocat`'s `size` productions to a server of its own, half of the moves over and half under way, after
/// giving each a domain that reaches it by its server's address, which the server it left then forwards.
pub(super) async fn moved(state: &AppState<Postgres>, size: usize) {
    let id = TeamId::parse("team_octocat").unwrap();
    let jar = cookie(&signed_in(state, "octocat").await);
    let team = Team { state, app: router(state.clone()), login: "octocat", id, jar };
    for i in 0..size {
        let to = team.add_server(size + i).await;
        let project = state.projects().get(&team.id, &format!("app-{i}")).await.unwrap().id;
        let domain = CustomDomain::parse(&format!("app-{i}.example"), &[]).unwrap();
        state.custom_domains.add(&project, &domain).await.unwrap();
        let from = ServerId::parse(&format!("srv_octocat_{i}")).unwrap();
        let over: &[MoveEvent] = if i.is_multiple_of(2) { &OVER } else { &[] };
        moves(state, &team.id, &project, (&from, &to), Timestamp::from_millis(NOW), over).await;
    }
}

/// Gives `octocat`'s `project` as many as `size` deployments, ten of them previews whose build waits: those it made that
/// wait.
pub(super) async fn deployed(state: &AppState<Postgres>, project: &str, size: usize) -> Vec<RevisionId> {
    let id = TeamId::parse("team_octocat").unwrap();
    let jar = cookie(&signed_in(state, "octocat").await);
    let team = Team { state, app: router(state.clone()), login: "octocat", id, jar };
    let path = format!("projects/{project}/deployments");
    let project = state.projects().get(&team.id, project).await.unwrap().id;
    let had = state.deployments().list(&project).await.unwrap().revisions.len();
    let mut waiting = Vec::new();
    for i in had..size {
        let branch = json!({"branch": format!("feature/{i}")});
        let started = team.ask(Method::POST, &path, Some(branch)).await;
        let revision = RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
        if i + 10 < size {
            let failed = BuildEnd::Failed("It did not build".to_owned());
            state.deployments().finish(&project, &revision, failed, Vec::new(), None, None).await.unwrap();
        } else {
            waiting.push(revision);
        }
    }
    waiting
}

/// Spreads `octocat`'s `project` from its home to two servers more, which serve it.
pub(super) async fn spread(state: &AppState<Postgres>, project: &str) {
    let id = TeamId::parse("team_octocat").unwrap();
    let jar = cookie(&signed_in(state, "octocat").await);
    let team = Team { state, app: router(state.clone()), login: "octocat", id, jar };
    let project = state.projects().get(&team.id, project).await.unwrap().id;
    for i in [100, 101] {
        let server = team.add_server(i).await;
        let (team, project, made_at) = (team.id.clone(), project.clone(), Timestamp::from_millis(NOW));
        let phase = SpreadPhase::Starting;
        let to = Spread { team, project, server, memory_mb: 512, phase, made_at, left_at: None };
        let (project, server) = (to.project.clone(), to.server.clone());
        assert!(state.servers.spread(to, failover::cutoff(made_at)).await.unwrap());
        assert!(state.servers.advance_spread(&project, &server, SpreadEvent::Serve).await.unwrap());
    }
}

struct Team<'a> {
    state: &'a AppState<Postgres>,
    app: Router,
    login: &'a str,
    id: TeamId,
    jar: String,
}

impl<'a> Team<'a> {
    /// `login`'s, with a cloud account, a bucket, and `size` servers with a project on each.
    async fn of(state: &'a AppState<Postgres>, login: &'a str, size: usize) -> Self {
        let id = TeamId::parse(&format!("team_{login}")).unwrap();
        state.accounts().add_member(&id, login).await.unwrap();
        let jar = cookie(&signed_in(state, login).await);
        let team = Self { state, app: router(state.clone()), login, id, jar };
        let cloud =
            json!({"provider": "hetzner", "region": "fra1", "max_servers": "2", "token": "provider-token"});
        team.ask(Method::POST, "clouds", Some(cloud)).await;
        let buckets = FakeBuckets::default();
        buckets.make("builds", "key", "secret");
        let place = BucketPlace::parse("https://s3.example.com", "eu", "builds", None).unwrap();
        state.storage(&team.id).connect(&buckets, place, "key", "secret").await.unwrap();
        for i in 0..size {
            team.add_app(i).await;
        }
        let variable = json!({"value": "x", "no_redeploy": true});
        team.ask(Method::PUT, &format!("projects/{PROJECT}/env/API_URL"), Some(variable)).await;
        let work = json!({"path": "/work"});
        team.ask(Method::POST, &format!("projects/{PROJECT}/jobs"), Some(work)).await;
        team.check(size).await;
        team
    }

    async fn ask(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        let headers = [(header::COOKIE, self.jar.as_str()), (header::ORIGIN, HERE)];
        let sent = send(&self.app, method, &format!("/v1/{path}"), &headers, body).await;
        assert!(sent.status.is_success(), "{path}: {}", String::from_utf8_lossy(&sent.body));
        serde_json::from_slice(&sent.body).unwrap()
    }

    /// The `i`th server with the `i`th project's production on it, a domain of its own, and for every fifth
    /// project a preview whose build waits, since no server takes previews.
    async fn add_app(&self, i: usize) {
        let (name, server) = (format!("app-{i}"), self.add_server(i).await);
        let made = json!({"name": name, "repo": format!("{}/{name}", self.login)});
        self.ask(Method::POST, "projects", Some(made)).await;
        let (deploy, now) = (format!("projects/{name}/deployments"), Timestamp::from_millis(NOW));
        let started = self.ask(Method::POST, &deploy, Some(json!({"branch": "main"}))).await;
        let revision = RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
        let project = self.state.projects().get(&self.id, &name).await.unwrap().id;
        let (deployments, built) = (self.state.deployments(), BuildEnd::Ready);
        deployments.finish(&project, &revision, built, Vec::new(), None, None).await.unwrap();
        let environment = EnvTarget::Production;
        let placement = Placement { project, environment, server, memory_mb: 512, placed_at: now };
        assert_eq!(self.state.servers.place(placement.clone()).await.unwrap(), Some(placement));
        let domain = json!({"domain": format!("www.{name}-{}.example", self.login)});
        self.ask(Method::POST, &format!("projects/{name}/domains"), Some(domain)).await;
        if i.is_multiple_of(5) {
            self.ask(Method::POST, &deploy, Some(json!({"branch": "feature/new"}))).await;
        }
    }

    async fn add_server(&self, i: usize) -> ServerId {
        let server = ServerId::parse(&format!("srv_{}_{i}", self.login)).unwrap();
        let (servers, now) = (&self.state.servers, Timestamp::from_millis(NOW));
        assert!(servers.seen(&server, &self.id, &report(), now).await.unwrap());
        let takes = BTreeSet::from(["build", "prod"].map(|label| ServerLabel::parse(label).unwrap()));
        assert!(servers.label(&self.id, &server, takes).await.unwrap());
        server
    }

    /// What the counts stand on: as many servers and projects as said, and the builds that should wait waiting.
    async fn check(&self, size: usize) {
        let servers = self.ask(Method::GET, "servers", None).await;
        assert_eq!(servers.as_array().unwrap().len(), size, "{servers}");
        let projects = self.ask(Method::GET, "projects", None).await;
        let projects = projects.as_array().unwrap();
        let waiting = projects.iter().filter(|project| project["newest"]["waits"].is_string()).count();
        assert_eq!((projects.len(), waiting), (size, size.div_ceil(5)), "{projects:?}");
    }
}

fn report() -> AgentReport {
    let address = Some("95.217.0.1".parse().unwrap());
    AgentReport { address, takes_spreads: true, ..AgentReport::new("0.3.0", Some(4_096)) }
}
