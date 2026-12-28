//! What a server is told is set aside there for each app (decision 0257), on its routes and on its build jobs: by what
//! the stores hold, whatever figures those are.

use std::collections::BTreeMap;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_domain::{
    MemoryFigure, MoveCause, MoveEvent, MoveId, MovePhase, Rebuild, RevisionId, SpreadPhase, TeamId,
    Timestamp, failover,
};
use weft_ports::{Clock, MoveStore, ProjectStore, ServerStore, Settings, SpreadStore};

use super::super::routing_table::table_for;
use super::super::standing_in_tests::points_at;
use super::super::tests::{AGENT_TOKEN, State, agent, authed, call, state};
use super::*;
use crate::job_details_reads::ReadJobDetails as _;
use crate::state::InMemory;
use EnvTarget::{Preview, Production};

/// A project's names, each without its scope and domain, and the figure its route says.
pub(super) type Figures = BTreeMap<String, Option<u64>>;

pub(super) fn id(server: &str) -> ServerId {
    ServerId::parse(server).unwrap()
}

pub(super) fn all(names: &[(&str, Option<u64>)]) -> Figures {
    names.iter().map(|(name, figure)| ((*name).to_owned(), *figure)).collect()
}

fn spread(project: &ProjectId, server: &str, memory_mb: u64) -> Spread {
    Spread {
        team: TeamId::first(),
        project: project.clone(),
        server: id(server),
        memory_mb,
        phase: SpreadPhase::Starting,
        made_at: Timestamp::from_millis(0),
        left_at: None,
    }
}

/// `project`'s production, booked from srv_a to srv_b.
pub(super) fn booked(project: &ProjectId, memory_mb: u64) -> Move {
    Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: TeamId::first(),
        project: project.clone(),
        environment: Production,
        from: id("srv_a"),
        to: id("srv_b"),
        memory_mb,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: Timestamp::from_millis(0),
        changed_at: Timestamp::from_millis(0),
        names_at: None,
        led_at: None,
        why: None,
    }
}

/// shop, on shop.example.com too, in a team of the servers srv_a, srv_b and srv_c.
pub(super) struct Shop {
    pub(super) state: State,
    pub(super) app: Router,
    pub(super) project: ProjectId,
}

impl Shop {
    pub(super) async fn new() -> Self {
        Self::in_state(state()).await
    }

    async fn in_state(state: State) -> Self {
        let app = super::super::router(state.clone());
        let new = json!({"name": "shop", "repo": "acme/shop"});
        let (_, made) = authed(&app, Method::POST, "/v1/projects", Some(new)).await;
        let project = ProjectId::parse(made["id"].as_str().unwrap()).unwrap();
        let domain = json!({"domain": "shop.example.com"});
        authed(&app, Method::POST, "/v1/projects/shop/domains", Some(domain)).await;
        let shop = Self { state, app, project };
        for server in ["srv_a", "srv_b", "srv_c"] {
            assert_eq!(shop.claims(server, None).await, Value::Null);
        }
        shop
    }

    /// shop with `production` and `previews` set aside, each on a server, and a build of main and one of idea there.
    pub(super) async fn on(production: (&str, u64), previews: (&str, u64)) -> (Self, [String; 2]) {
        let shop = Self::new().await;
        shop.sets_aside(Production, production).await;
        shop.sets_aside(Preview, previews).await;
        let built = [shop.built(production.0, "main").await, shop.built(previews.0, "idea").await];
        (shop, built)
    }

    /// shop's project says `memory_mb` for `environment`, which its next deploy is handed out with.
    pub(super) async fn says(&self, environment: EnvTarget, memory_mb: u64) {
        let figure = MemoryFigure::parse(&memory_mb.to_string()).unwrap();
        let mut says = |settings: &mut Settings| {
            match environment {
                Production => settings.memory.production = figure,
                Preview => settings.memory.previews = figure,
            }
            true
        };
        assert!(self.state.projects.change_settings(&self.project, &mut says).await.unwrap().is_some());
    }

    /// The app is on `server` with `memory_mb`, which shop says too: a deploy keeps to what its project says.
    pub(super) async fn sets_aside(&self, environment: EnvTarget, (server, memory_mb): (&str, u64)) {
        self.says(environment, memory_mb).await;
        let (project, server, placed_at) = (self.project.clone(), id(server), self.state.clock.now());
        let placement = Placement { project, environment, server, memory_mb, placed_at };
        assert_eq!(self.state.servers.place(placement.clone()).await.unwrap(), Some(placement));
    }

    /// The work `server` is handed, as its agent claims with the build of `missing` gone from its folder. Every agent
    /// takes figures but srv_b's, which holds production to 512 MB.
    pub(super) async fn claims(&self, server: &str, missing: Option<&str>) -> Value {
        let at = format!("203.0.113.{}", server.as_bytes().last().unwrap());
        let missing: Vec<_> =
            missing.iter().map(|gone| json!({"project": self.project.as_str(), "revision": gone})).collect();
        let hello = json!({"server": server, "memory_mb": 8192, "address": at, "spreads": true,
                           "takes_memory": server != "srv_b", "folder": "fld_1", "missing": missing});
        let (status, claimed) = agent(&self.app, "/v1/agent/claim", hello).await;
        assert_eq!(status, StatusCode::OK, "{claimed}");
        claimed["job"].clone()
    }

    pub(super) async fn deploys(&self, branch: &str) -> String {
        let path = "/v1/projects/shop/deployments";
        let (_, made) = authed(&self.app, Method::POST, path, Some(json!({"branch": branch}))).await;
        made["id"].as_str().unwrap().to_owned()
    }

    /// A deploy of `branch`, built and live on `server`.
    pub(super) async fn built(&self, server: &str, branch: &str) -> String {
        let revision = self.deploys(branch).await;
        let job = self.claims(server, None).await;
        self.ends(server, &job).await;
        revision
    }

    /// `server` built `job`, which is ready.
    pub(super) async fn ends(&self, server: &str, job: &Value) {
        let report = format!("/v1/agent/jobs/{}/report", job["id"].as_str().unwrap());
        let done = json!({"server": server, "succeeded": true, "commit": "c".repeat(40)});
        assert_eq!(agent(&self.app, &report, done).await.0, StatusCode::OK);
    }

    /// The figure on the job `server` is handed to build `revision` again.
    pub(super) async fn builds_again(&self, server: &str, revision: &str) -> Option<u64> {
        let work = self.claims(server, Some(revision)).await["work"].clone();
        assert_eq!((&work["again"], work["revision"].as_str()), (&json!(true), Some(revision)), "{work}");
        work["memory_mb"].as_u64()
    }

    /// The figure a build of `revision` made again on `server` would say, with no claim that reads the stores before.
    pub(super) async fn job_says(&self, server: &str, revision: &str, runs_as: EnvTarget) -> Option<u64> {
        let project = self.state.projects().get(&TeamId::first(), "shop").await.unwrap();
        let kind = JobKind::Build {
            project: project.id.clone(),
            revision: RevisionId::parse(revision).unwrap(),
            repo: project.repo.clone(),
            branch: "main".to_owned(),
            environment: runs_as,
            commit: None,
            root: None,
            pushed: false,
            again: Some(Rebuild { server: id(server), folder: "fld_1".to_owned(), round: 0 }),
            ahead: false,
        };
        let (team, its) = (TeamId::first(), (&project.id, kind.revision()));
        let of = std::slice::from_ref(&project.id);
        let details = InMemory::job_details(&self.state, &team, its, of).await.unwrap();
        for_job(&details, &id(server), &kind, &[runs_as]).map(NonZeroU64::get)
    }

    pub(super) async fn told(&self, server: &str) -> Figures {
        let path = format!("/v1/agent/routes?server={server}");
        let (status, table) = call(&self.app, Method::GET, &path, None, Some(AGENT_TOKEN)).await;
        assert_eq!(status, StatusCode::OK, "{table}");
        let routes = ["routes", "private"].iter().filter_map(|kind| table.get(kind)?.as_array()).flatten();
        let name =
            |route: &Value| route["host"].as_str().unwrap().split("-1757ems0").next().unwrap().to_owned();
        routes.map(|route| (name(route), route.get("memory_mb").and_then(Value::as_u64))).collect()
    }

    /// Production spreads to `server`, where the store sets aside what its home has.
    pub(super) async fn spreads(&self, server: &str) {
        let now = self.state.clock.now();
        let spread = Spread { made_at: now, ..spread(&self.project, server, 0) };
        assert!(self.state.servers.spread(spread, failover::cutoff(now)).await.unwrap());
    }

    /// Production is booked from srv_a to srv_b, whose agent takes no figures, with `memory_mb` held there.
    pub(super) async fn books(&self, memory_mb: u64) -> MoveId {
        let now = self.state.clock.now();
        let booking = Move { booked_at: now, changed_at: now, ..booked(&self.project, memory_mb) };
        let moving = booking.id.clone();
        assert!(self.state.servers.book(booking).await.unwrap(), "booked");
        moving
    }

    pub(super) async fn takes(&self, moving: &MoveId, event: MoveEvent) {
        let now = self.state.clock.now();
        assert!(self.state.servers.advance(moving, event, now, None).await.unwrap(), "{event:?}");
    }

    /// The move switches right after the second read from now, of the spreads and then of the placements.
    fn switches_between_two_reads(&self, moving: MoveId) {
        let now = self.state.clock.now();
        self.state.servers.after_the_next_read(move |servers| {
            servers.after_the_next_read(move |servers| {
                let switching = pin!(servers.advance(&moving, MoveEvent::Switch, now, None));
                // The fake answers at once.
                let done = switching.poll(&mut Context::from_waker(Waker::noop()));
                assert!(matches!(done, Poll::Ready(Ok(true))), "it switches");
            });
        });
    }
}

/// Production's names: its own, its custom domain's and its branch's.
pub(super) fn production(figure: Option<u64>) -> Vec<(&'static str, Option<u64>)> {
    vec![("shop", figure), ("shop.example.com", figure), ("main--shop", figure)]
}

#[tokio::test]
async fn each_route_says_what_is_set_aside_on_the_asking_server_for_the_app_it_runs_as() {
    let (shop, _) = Shop::on(("srv_a", 300), ("srv_a", 200)).await;
    let with_previews = |figure| all(&[production(figure), vec![("idea--shop", Some(200))]].concat());
    assert_eq!(shop.told("srv_a").await, with_previews(Some(300)), "where it is placed");
    assert_eq!(shop.told("srv_c").await, all(&[]));
    shop.spreads("srv_c").await;
    assert_eq!(shop.told("srv_c").await, all(&production(Some(300))), "where it spreads");

    let moving = shop.books(512).await;
    assert_eq!(shop.told("srv_a").await, with_previews(Some(300)), "booked: it runs there as before");
    assert_eq!(shop.told("srv_b").await, all(&production(Some(512))), "what the move booked");
    shop.takes(&moving, MoveEvent::Stage).await;
    assert_eq!(shop.told("srv_a").await, with_previews(Some(300)), "also while it leaves");
    assert_eq!(shop.told("srv_b").await, all(&production(Some(512))));
    for event in [MoveEvent::Switch, MoveEvent::Start] {
        shop.takes(&moving, event).await;
        assert_eq!(shop.told("srv_a").await, with_previews(None), "{event:?}: it only passes production on");
        assert_eq!(shop.told("srv_b").await, all(&production(Some(512))), "{event:?}: it is placed there");
    }
    assert_eq!(shop.told("srv_c").await, all(&production(Some(300))), "the spread is as it was");

    let table = table_for(&shop.state, &TeamId::first(), None).await.ok().unwrap();
    assert_eq!(table.routes.len(), 4);
    assert!(table.routes.iter().all(|route| route.memory_mb.is_none()), "no server asks");
}

/// Whatever a server is to an app at once by reads made one after the other, and with a figure of its own for each.
#[test]
fn a_placements_figure_comes_before_a_spreads_and_a_spreads_before_a_moves() {
    let shop = ProjectId::parse("prj_shop").unwrap();
    let placed = |server| Placement {
        project: shop.clone(),
        environment: Production,
        server: id(server),
        memory_mb: 300,
        placed_at: Timestamp::from_millis(0),
    };
    let (home, stale) = ([placed("srv_b")], [placed("srv_a")]);
    let serves = |phase| [Spread { phase, ..spread(&shop, "srv_b", 128) }];
    let moves = |phase| [Move { phase, ..booked(&shop, 150) }];
    let told = |server, placements: &[Placement], spreads: &[Spread], moving: &[Move]| {
        let memory = Memory::on(&id(server), placements, spreads, moving);
        assert_eq!(memory.of(&shop, Preview), None, "production's is not the previews'");
        memory.of(&shop, Production).map(NonZeroU64::get)
    };
    for phase in [MovePhase::Booked, MovePhase::Staged, MovePhase::Switched, MovePhase::Started] {
        let (spreads, moving) = (serves(SpreadPhase::Serving), moves(phase));
        assert_eq!(told("srv_b", &home, &spreads, &moving), Some(300), "{phase:?}");
        assert_eq!(told("srv_b", &stale, &spreads, &moving), Some(128), "{phase:?}");
        assert_eq!(told("srv_b", &stale, &[], &moving), Some(150), "{phase:?}");
        let kept = (!phase.forwards()).then_some(300);
        assert_eq!(told("srv_a", &stale, &[], &moving), kept, "{phase:?}: forwarded from the switch on");
    }
    for phase in [SpreadPhase::Starting, SpreadPhase::Serving, SpreadPhase::Leaving] {
        assert_eq!(told("srv_b", &stale, &serves(phase), &[]), Some(128), "{phase:?}");
    }
    assert_eq!(told("srv_b", &stale, &serves(SpreadPhase::None), &moves(MovePhase::Done)), None, "all over");
    assert_eq!(told("srv_c", &home, &serves(SpreadPhase::Serving), &moves(MovePhase::Booked)), None);
}

#[tokio::test]
async fn a_private_projects_routes_say_it_as_an_open_ones_do() {
    let (shop, _) = Shop::on(("srv_a", 300), ("srv_a", 200)).await;
    authed(&shop.app, Method::DELETE, "/v1/projects/shop/domains/shop.example.com", None).await;
    let on = json!({"private": "on"});
    let (status, said) = authed(&shop.app, Method::PUT, "/v1/projects/shop/access/private", Some(on)).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    let figures = [("shop", Some(300)), ("main--shop", Some(300)), ("idea--shop", Some(200))];
    assert_eq!(shop.told("srv_a").await, all(&figures));
}

/// Promoted before decision 0248: one deployment is production's app and the previews'.
#[tokio::test]
async fn a_preview_production_serves_has_each_apps_figure_where_that_app_is() {
    let main = ("main--shop", Some(512));
    let live = [("shop", Some(512)), ("shop.example.com", Some(512)), main];
    let idea = ("idea--shop", Some(256));

    let (shop, [_, preview]) = Shop::on(("srv_a", 512), ("srv_b", 256)).await;
    points_at(&shop.state, "shop", &preview).await;
    assert_eq!(shop.told("srv_a").await, all(&live));
    assert_eq!(shop.told("srv_b").await, all(&[idea]));
    assert_eq!(shop.builds_again("srv_a", &preview).await, Some(512));
    assert_eq!(shop.builds_again("srv_b", &preview).await, Some(256));

    let (shop, [_, preview]) = Shop::on(("srv_a", 512), ("srv_a", 256)).await;
    points_at(&shop.state, "shop", &preview).await;
    assert_eq!(shop.told("srv_a").await, all(&[&live[..], &[idea]].concat()));
    assert_eq!(shop.builds_again("srv_a", &preview).await, Some(512), "one process, and production's");
}

#[tokio::test]
async fn an_app_placed_nowhere_has_no_figure() {
    let shop = Shop::new().await;
    shop.sets_aside(Preview, ("srv_b", 256)).await;
    let preview = shop.built("srv_b", "idea").await;
    points_at(&shop.state, "shop", &preview).await;
    let nowhere = [("shop", None), ("shop.example.com", None)];
    assert_eq!(shop.told("srv_a").await, all(&nowhere));
    assert_eq!(shop.told("srv_b").await, all(&[&nowhere[..], &[("idea--shop", Some(256))]].concat()));
}

#[tokio::test]
async fn a_first_deploy_has_the_figure_its_own_claim_set_aside() {
    for (branch, figure) in [("main", 512), ("idea", 256)] {
        let shop = Shop::new().await;
        assert_eq!(
            shop.state.servers.placements_of(std::slice::from_ref(&shop.project)).await.unwrap(),
            [],
            "nothing is placed before the claim"
        );
        shop.deploys(branch).await;
        let job = shop.claims("srv_a", None).await;
        assert_eq!(job["work"]["memory_mb"], figure, "{job}");
        let placed = shop.state.servers.placements_of(std::slice::from_ref(&shop.project)).await.unwrap();
        assert_eq!(placed.iter().map(|p| p.memory_mb).collect::<Vec<_>>(), [figure]);
    }
}

#[tokio::test]
async fn a_figure_the_store_holds_is_the_one_the_job_and_the_routes_say() {
    let shop = Shop::new().await;
    shop.sets_aside(Production, ("srv_a", 128)).await;
    shop.deploys("main").await;
    let job = shop.claims("srv_a", None).await;
    assert_eq!(job["work"]["memory_mb"], 128, "{job}");
    let done = json!({"server": "srv_a", "succeeded": true});
    let report = format!("/v1/agent/jobs/{}/report", job["id"].as_str().unwrap());
    assert_eq!(agent(&shop.app, &report, done).await.0, StatusCode::OK);
    assert_eq!(shop.told("srv_a").await, all(&production(Some(128))));
}

#[tokio::test]
async fn a_build_made_again_has_the_figure_of_the_move_or_the_spread_it_is_for() {
    let (shop, [live, _]) = Shop::on(("srv_a", 300), ("srv_a", 200)).await;
    shop.spreads("srv_c").await;
    shop.books(512).await;
    assert_eq!(shop.builds_again("srv_b", &live).await, Some(512), "production moves there");
    assert_eq!(shop.builds_again("srv_c", &live).await, Some(300), "production spreads there");
    assert_eq!(shop.builds_again("srv_a", &live).await, Some(300), "production is placed there");
}

/// The placements say srv_a still, and the moves that it is srv_b's.
#[tokio::test]
async fn a_switch_between_the_reads_leaves_neither_a_route_nor_a_job_of_the_target_without_a_figure() {
    for of_a_job in [false, true] {
        let (shop, [live, _]) = Shop::on(("srv_a", 300), ("srv_a", 200)).await;
        let moving = shop.books(512).await;
        shop.takes(&moving, MoveEvent::Stage).await;
        shop.switches_between_two_reads(moving);
        if of_a_job {
            assert_eq!(shop.job_says("srv_b", &live, Production).await, Some(512));
        } else {
            assert_eq!(shop.told("srv_b").await, all(&production(Some(512))));
        }
        let placed = shop.state.servers.placements_of(std::slice::from_ref(&shop.project)).await.unwrap();
        assert!(placed.iter().any(|p| p.server == id("srv_b")), "it switched meanwhile");
    }
}

#[path = "failover_memory_tests.rs"]
mod of_a_failed_server;
