//! What `servers.list` says of a team that has a row of every kind, byte for byte, beside another team that has the
//! same: neither is shown anything of the other's, and neither's list reads the other's rows.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::json;
use weft_adapter_fakes::ManualClock;
use weft_domain::{
    AgentReport, Awake, CloudAccount, CloudKind, CloudServer, ConnectionKey, CustomDomain, EnvTarget,
    HygieneBody, MachineId, Move, MoveCause, MoveEvent, MoveId, MovePhase, Placement, ProjectId, ScalingMode,
    ServerApp, ServerApps, ServerConnection, ServerId, Spread, SpreadEvent, SpreadPhase, SshTarget, Standing,
    TeamId, Timestamp, failover,
};
use weft_ports::{AppStateStore, CloudStore, DomainStore, HygieneStore, MoveStore, ServerStore, SpreadStore};

use super::router;
use super::session_tests::send;
use super::tests::{call, state};
use crate::state::{AppState, Stores};

pub(super) const NOW: Timestamp = Timestamp::from_millis(100_000_000);

/// What `servers.list` answers `octocat`'s team, a server a line.
const OCTOCATS: &str = include_str!("server_list_teams_tests.json");

/// A team whose every name, address and id says whose it is.
pub(super) struct Team<'a, S: Stores> {
    pub(super) state: &'a AppState<S>,
    pub(super) login: &'a str,
    /// What the names of its projects begin with.
    prefix: &'a str,
    pub(super) id: TeamId,
    pub(super) token: String,
}

impl<'a, S: Stores> Team<'a, S> {
    /// `login`'s: `shop` spread from `home` to `more`, `docs` on its way from `home` to `next`, `blog` moved off
    /// `quiet`, which still forwards its domain and is offline, `gone` removed, `full` draining, `ssh` connected and not
    /// installed, `lost` the same with its key revoked, and in a cloud `made` with no machine yet and `born` with one.
    pub(super) async fn of(state: &'a AppState<S>, app: &Router, login: &'a str) -> Self {
        Self::with_names(state, app, login, login).await
    }

    /// The same, with projects whose names begin with `prefix`, which may be another team's.
    pub(super) async fn with_names(
        state: &'a AppState<S>,
        app: &Router,
        login: &'a str,
        prefix: &'a str,
    ) -> Self {
        let id = TeamId::parse(&format!("team_{login}")).unwrap();
        let (member, _) = state.accounts().add_member(&id, login).await.unwrap();
        let account = weft_testkit::github_account(&member);
        let token = state.accounts().issue_token(&id, &account).await.unwrap().token;
        let team = Self { state, login, prefix, id, token };
        for (server, last) in [("home", 1), ("more", 2), ("next", 3), ("gone", 4), ("full", 6)] {
            team.calls_in(server, last, NOW).await;
        }
        team.calls_in("quiet", 5, NOW.minus(Duration::from_secs(600))).await;
        let [shop, docs, blog] = team.apps(app).await;
        team.moves(&blog, "quiet", "home", &OVER).await;
        team.moves(&docs, "home", "next", &[]).await;
        team.spreads(&shop, "more").await;
        for server in ["home", "quiet", "gone"] {
            team.says_it_runs(&shop, server).await;
        }
        team.has_the_rest().await;
        team
    }

    /// What no app decides: how servers are, which leave the pool, and those that are not servers yet.
    async fn has_the_rest(&self) {
        for server in ["home", "gone"] {
            self.says_how_it_is(server).await;
        }
        self.drains("gone").await;
        assert!(self.state.servers.retire(&self.server("gone")).await.unwrap());
        self.drains("full").await;
        self.connects("more", true).await;
        self.connects("ssh", true).await;
        self.connects("lost", false).await;
        self.connects_a_cloud().await;
        self.makes("made", None).await;
        self.makes("born", Some("4711")).await;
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

    async fn drains(&self, server: &str) {
        let (servers, server) = (&self.state.servers, self.server(server));
        assert!(servers.stand(&server, Standing::Active, Standing::Draining, false).await.unwrap());
    }

    async fn says_how_it_is(&self, server: &str) {
        let said = json!({"security_updates_pending": 3, "reboot_required": true, "unattended_upgrades": "active", "version_drift": false});
        let body: HygieneBody = serde_json::from_value(said).unwrap();
        self.state.hygiene.record(&self.id, body.into_report(self.server(server), NOW)).await.unwrap();
    }

    pub(super) fn server(&self, name: &str) -> ServerId {
        ServerId::parse(&format!("srv_{}_{name}", self.login)).unwrap()
    }

    /// `server`, at 203.0.113.`last`, last called at `at`.
    pub(super) async fn calls_in(&self, server: &str, last: u8, at: Timestamp) {
        let address = Some([203, 0, 113, last].into());
        let report = AgentReport { address, takes_spreads: true, ..AgentReport::new("0.3.0", Some(8_192)) };
        assert!(self.state.servers.seen(&self.server(server), &self.id, &report, at).await.unwrap());
    }

    pub(super) fn called(&self, project: &str) -> String {
        format!("{}-{project}", self.prefix)
    }

    pub(super) async fn project(&self, app: &Router, name: &str) -> ProjectId {
        let name = self.called(name);
        let made = json!({"name": name, "repo": format!("acme/{name}")});
        let (status, made) = call(app, Method::POST, "/v1/projects", Some(made), Some(&self.token)).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        ProjectId::parse(made["id"].as_str().unwrap()).unwrap()
    }

    pub(super) async fn place(&self, project: &ProjectId, environment: EnvTarget, server: &str) {
        let (project, server) = (project.clone(), self.server(server));
        let placement = Placement { project, environment, server, memory_mb: 512, placed_at: NOW };
        assert_eq!(self.state.servers.place(placement.clone()).await.unwrap(), Some(placement));
    }

    pub(super) async fn moves(&self, project: &ProjectId, from: &str, to: &str, steps: &[MoveEvent]) {
        let (from, to) = (self.server(from), self.server(to));
        moves(self.state, &self.id, project, (&from, &to), NOW, steps).await;
    }

    pub(super) async fn spreads(&self, project: &ProjectId, server: &str) {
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
            over_memory: None,
        };
        let said =
            ServerApps { server: self.server(server), at: NOW, apps: vec![app], tls: Default::default() };
        self.state.app_states.record(&self.id, said).await.unwrap();
    }

    /// Weft holds a key for it if `held`, and none if that was revoked.
    async fn connects(&self, server: &str, held: bool) {
        let id = self.server(server);
        let public_key = format!("ssh-ed25519 AAAA weft@{id}");
        let connection = ServerConnection {
            id,
            team: self.id.clone(),
            target: SshTarget::parse(&format!("{server}.{}.example", self.login), None, None).unwrap(),
            key: held.then(|| ConnectionKey { public_key, sealed_key: b"sealed".to_vec() }),
            host_key: None,
            created_at: NOW,
            keep_key: true,
            key_mark: 0,
        };
        self.state.servers.connect(connection, None).await.unwrap().unwrap();
    }

    async fn connects_a_cloud(&self) {
        let account = CloudAccount {
            team: self.id.clone(),
            kind: CloudKind::Hetzner,
            region: format!("{}-1", self.login),
            max_servers: 2,
            scaling: ScalingMode::Off,
            sealed_token: b"sealed".to_vec(),
            created_at: NOW,
            price: None,
            size: None,
        };
        self.state.clouds.connect(account).await.unwrap();
    }

    async fn makes(&self, server: &str, machine: Option<&str>) {
        let made = CloudServer {
            id: self.server(server),
            team: self.id.clone(),
            kind: CloudKind::Hetzner,
            machine: machine.map(|id| MachineId::parse(id).unwrap()),
            region: format!("{}-1", self.login),
            created_at: NOW,
            size: None,
            price: None,
        };
        self.state.clouds.created(made).await.unwrap();
    }

    /// What `servers.list` answers the team, as it goes over the wire.
    pub(super) async fn listed(&self, app: &Router) -> String {
        let bearer = format!("Bearer {}", self.token);
        let headers = [(header::AUTHORIZATION, bearer.as_str())];
        let sent = send(app, Method::GET, "/v1/servers", &headers, None).await;
        assert_eq!(sent.status, StatusCode::OK);
        String::from_utf8(sent.body).unwrap()
    }
}

/// What `servers.list` answers the team of `login`, whichever stores its servers are in.
pub(super) fn expected(login: &str) -> String {
    OCTOCATS.lines().collect::<String>().replace("octocat", login)
}

/// The steps of a move from its booking until it is over.
pub(super) const OVER: [MoveEvent; 4] =
    [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start, MoveEvent::End];

/// `project`'s production, of `team`, is booked from one server to the other at `at`, and its move takes `steps`.
pub(super) async fn moves<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    project: &ProjectId,
    (from, to): (&ServerId, &ServerId),
    at: Timestamp,
    steps: &[MoveEvent],
) {
    let id = MoveId::parse(&from.as_str().replacen("srv_", "mov_", 1)).unwrap();
    let booking = Move {
        id: id.clone(),
        team: team.clone(),
        project: project.clone(),
        environment: EnvTarget::Production,
        from: from.clone(),
        to: to.clone(),
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: at,
        changed_at: at,
        names_at: None,
        led_at: None,
        why: None,
    };
    assert!(state.servers.book(booking).await.unwrap());
    for step in steps {
        assert!(state.servers.advance(&id, *step, at, None).await.unwrap());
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
    assert_eq!(octocats, expected("octocat"));
    assert_eq!(alone, expected("octocat"), "as before the other team had anything");
    assert_eq!(hubots, expected("hubot"));
    assert_eq!(state.servers.whole_reads(), read, "a list read every team's placements, moves or spreads");
}
