//! What `servers.list` says of a team that has a row of every kind, byte for byte, beside another team that has the
//! same: neither is shown anything of the other's, and neither's list reads the other's rows.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::json;
use weft_adapter_fakes::ManualClock;
use weft_domain::{
    AgentReport, Awake, CloudAccount, CloudKind, CloudServer, ConnectionKey, CustomDomain, EnvTarget, Move,
    MoveCause, MoveEvent, MoveId, MovePhase, Placement, ProjectId, ScalingMode, ServerApp, ServerApps,
    ServerConnection, ServerId, Spread, SpreadEvent, SpreadPhase, SshTarget, Standing, TeamId, Timestamp,
    failover,
};
use weft_ports::{AppStateStore, CloudStore, DomainStore, MoveStore, ServerStore, SpreadStore};

use super::router;
use super::session_tests::send;
use super::team_tests::member_of;
use super::tests::{State, call, state};

const NOW: Timestamp = Timestamp::from_millis(100_000_000);

/// What `servers.list` answers `octocat`'s team, a server a line.
const OCTOCATS: &str = include_str!("server_list_teams_tests.json");

/// A team whose every name, address and id says whose it is.
struct Team<'a> {
    state: &'a State,
    login: &'a str,
    id: TeamId,
    token: String,
}

impl<'a> Team<'a> {
    /// `login`'s: `shop` spread from `home` to `more`, `docs` on its way from `home` to `next`, `blog` moved off
    /// `quiet`, which still forwards its domain and is offline, `gone` removed, `ssh` connected and not installed, and
    /// `made` being made in a cloud.
    async fn of(state: &'a State, app: &Router, login: &'a str) -> Self {
        let token = member_of(state, &format!("team_{login}"), login).await;
        let id = TeamId::parse(&format!("team_{login}")).unwrap();
        let team = Self { state, login, id, token };
        for (server, last) in [("home", 1), ("more", 2), ("next", 3), ("gone", 4)] {
            team.calls_in(server, last, NOW).await;
        }
        team.calls_in("quiet", 5, NOW.minus(Duration::from_secs(600))).await;
        let [shop, docs, blog] = team.apps(app).await;
        let steps = [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start, MoveEvent::End];
        team.moves(&blog, "quiet", "home", &steps).await;
        team.moves(&docs, "home", "next", &[]).await;
        team.spreads(&shop, "more").await;
        for server in ["home", "quiet", "gone"] {
            team.says_it_runs(&shop, server).await;
        }
        team.removes("gone").await;
        team.connects("more").await;
        team.connects("ssh").await;
        team.makes("made").await;
        team
    }

    /// `shop`, `docs` and `blog` where they are before anything moves, and the domain that reaches `blog` by address.
    async fn apps(&self, app: &Router) -> [ProjectId; 3] {
        let shop = self.project(app, "shop").await;
        let docs = self.project(app, "docs").await;
        let blog = self.project(app, "blog").await;
        self.place(&shop, EnvTarget::Production, "home").await;
        self.place(&shop, EnvTarget::Preview, "more").await;
        self.place(&docs, EnvTarget::Production, "home").await;
        self.place(&blog, EnvTarget::Production, "quiet").await;
        let domain = CustomDomain::parse(&format!("{}.example", self.login), &[]).unwrap();
        self.state.custom_domains.add(&blog, &domain).await.unwrap();
        [shop, docs, blog]
    }

    async fn removes(&self, server: &str) {
        let (servers, server) = (&self.state.servers, self.server(server));
        assert!(servers.stand(&server, Standing::Active, Standing::Draining, false).await.unwrap());
        assert!(servers.retire(&server).await.unwrap());
    }

    fn server(&self, name: &str) -> ServerId {
        ServerId::parse(&format!("srv_{}_{name}", self.login)).unwrap()
    }

    /// `server`, at 203.0.113.`last`, last called at `at`.
    async fn calls_in(&self, server: &str, last: u8, at: Timestamp) {
        let address = Some([203, 0, 113, last].into());
        let report = AgentReport { address, takes_spreads: true, ..AgentReport::new("0.3.0", Some(8_192)) };
        assert!(self.state.servers.seen(&self.server(server), &self.id, &report, at).await.unwrap());
    }

    async fn project(&self, app: &Router, name: &str) -> ProjectId {
        let name = format!("{}-{name}", self.login);
        let made = json!({"name": name, "repo": format!("acme/{name}")});
        let (status, made) = call(app, Method::POST, "/v1/projects", Some(made), Some(&self.token)).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        ProjectId::parse(made["id"].as_str().unwrap()).unwrap()
    }

    async fn place(&self, project: &ProjectId, environment: EnvTarget, server: &str) {
        let (project, server) = (project.clone(), self.server(server));
        let placement = Placement { project, environment, server, memory_mb: 512, placed_at: NOW };
        assert_eq!(self.state.servers.place(placement.clone()).await.unwrap(), Some(placement));
    }

    /// `project`'s production is booked from `from` to `to`, and its move takes `steps`.
    async fn moves(&self, project: &ProjectId, from: &str, to: &str, steps: &[MoveEvent]) {
        let id = MoveId::parse(&format!("mov_{}_{from}", self.login)).unwrap();
        let booking = Move {
            id: id.clone(),
            team: self.id.clone(),
            project: project.clone(),
            environment: EnvTarget::Production,
            from: self.server(from),
            to: self.server(to),
            memory_mb: 512,
            phase: MovePhase::Booked,
            cause: MoveCause::Drain,
            booked_at: NOW,
            changed_at: NOW,
            names_at: None,
            led_at: None,
            why: None,
        };
        assert!(self.state.servers.book(booking).await.unwrap());
        for step in steps {
            assert!(self.state.servers.advance(&id, *step, NOW, None).await.unwrap());
        }
    }

    async fn spreads(&self, project: &ProjectId, server: &str) {
        let (servers, server) = (&*self.state.servers, self.server(server));
        let spread = Spread {
            team: self.id.clone(),
            project: project.clone(),
            server: server.clone(),
            memory_mb: 512,
            phase: SpreadPhase::Starting,
            made_at: NOW,
            left_at: None,
        };
        assert!(servers.spread(spread, failover::cutoff(NOW)).await.unwrap());
        assert!(servers.advance_spread(project, &server, SpreadEvent::Serve).await.unwrap());
    }

    async fn says_it_runs(&self, project: &ProjectId, server: &str) {
        let app = ServerApp {
            project: project.clone(),
            revision: "rev_1".to_owned(),
            awake: Awake::Running,
            last_visit: None,
            freeze_after: None,
            stands_in_for: None,
        };
        let said =
            ServerApps { server: self.server(server), at: NOW, apps: vec![app], tls: Default::default() };
        self.state.app_states.record(&self.id, said).await.unwrap();
    }

    async fn connects(&self, server: &str) {
        let id = self.server(server);
        let public_key = format!("ssh-ed25519 AAAA weft@{id}");
        let connection = ServerConnection {
            id,
            team: self.id.clone(),
            target: SshTarget::parse(&format!("{server}.{}.example", self.login), None, None).unwrap(),
            key: Some(ConnectionKey { public_key, sealed_key: b"sealed".to_vec() }),
            host_key: None,
            created_at: NOW,
            keep_key: true,
            key_mark: 0,
        };
        self.state.servers.connect(connection, None).await.unwrap().unwrap();
    }

    async fn makes(&self, server: &str) {
        let (team, kind) = (self.id.clone(), CloudKind::Hetzner);
        let region = format!("{}-1", self.login);
        let account = CloudAccount {
            team: team.clone(),
            kind,
            region: region.clone(),
            max_servers: 2,
            scaling: ScalingMode::Off,
            sealed_token: b"sealed".to_vec(),
            created_at: NOW,
            price: None,
            size: None,
        };
        self.state.clouds.connect(account).await.unwrap();
        let id = self.server(server);
        let made =
            CloudServer { id, team, kind, machine: None, region, created_at: NOW, size: None, price: None };
        self.state.clouds.created(made).await.unwrap();
    }

    /// What `servers.list` answers the team, as it goes over the wire.
    async fn listed(&self, app: &Router) -> String {
        let bearer = format!("Bearer {}", self.token);
        let headers = [(header::AUTHORIZATION, bearer.as_str())];
        let sent = send(app, Method::GET, "/v1/servers", &headers, None).await;
        assert_eq!(sent.status, StatusCode::OK);
        String::from_utf8(sent.body).unwrap()
    }
}

#[tokio::test]
async fn each_of_two_teams_with_a_row_of_every_kind_is_listed_its_own_alone_and_no_row_of_the_other_is_read()
{
    let mut state = state();
    state.clock = Arc::new(ManualClock::at(NOW.as_millis()));
    let app = router(state.clone());
    let octocat = Team::of(&state, &app, "octocat").await;
    let alone = octocat.listed(&app).await;
    let hubot = Team::of(&state, &app, "hubot").await;

    let read = state.servers.whole_reads();
    let (octocats, hubots) = (octocat.listed(&app).await, hubot.listed(&app).await);
    let expected: String = OCTOCATS.lines().collect();
    assert_eq!(octocats, expected);
    assert_eq!(alone, expected, "as before the other team had anything");
    assert_eq!(hubots, expected.replace("octocat", "hubot"));
    assert_eq!(state.servers.whole_reads(), read, "a list read every team's placements, moves or spreads");
}
