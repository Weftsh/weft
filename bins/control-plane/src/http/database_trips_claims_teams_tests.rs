//! A claim is its server's team's: two teams in one database, each with a server that apps leave and one they come to.
//! `specs/tla/Placement.tla` weighs only the servers of an app's own team (`PlacementMC.must-fail-teamless.cfg`) and has
//! each server ask for its own team's builds (`PlacementMC.must-fail-unfiltered.cfg`). And what every team has placed,
//! spread and moving, which grows with each customer, is read by no statement of a claim.

use std::collections::{BTreeMap, BTreeSet};

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use weft_adapter_fakes::FakeBuckets;
use weft_application::ServerKeys;
use weft_domain::{
    BucketPlace, BuildSetting, EnvTarget, Move, MoveCause, MoveId, MovePhase, Placement, Project, RepoRef,
    ServerId, ServerLabel, TeamId, WebhookEventType,
};
use weft_ports::{MoveStore as _, ProjectStore as _, ServerStore as _};
use weft_testkit::project_store::project;

use super::super::super::session_tests::send;
use super::super::MOST_CALLS;
use super::super::relay::{Relay, Trip, new_database, run};
use super::super::teams::plane;
use crate::http::router;
use crate::state::{AppState, Postgres};

#[path = "database_trips_servers_teams_tests.rs"]
mod servers;
#[path = "database_trips_turns_teams_tests.rs"]
mod turns;

/// One team, whose server `srv_<name>_1` its apps are placed on, and `srv_<name>_2`.
struct Team<'a> {
    state: &'a AppState<Postgres>,
    app: Router,
    name: &'a str,
    memory_mb: u64,
}

impl<'a> Team<'a> {
    /// `name`'s, with two servers of `memory_mb` that have called in, and a bucket.
    async fn of(state: &'a AppState<Postgres>, name: &'a str, memory_mb: u64) -> Self {
        let team = Self { state, app: router(state.clone()), name, memory_mb };
        let buckets = FakeBuckets::default();
        buckets.make("builds", "key", "secret");
        let place = BucketPlace::parse("https://s3.example.com", "eu", "builds", None).unwrap();
        state.storage(&team.id()).connect(&buckets, place, "key", "secret").await.unwrap();
        for i in [1, 2] {
            assert_eq!(team.claims(i).await, None);
        }
        team
    }

    fn id(&self) -> TeamId {
        TeamId::parse(&format!("team_{}", self.name)).unwrap()
    }

    fn server(&self, i: usize) -> ServerId {
        ServerId::parse(&format!("srv_{}_{i}", self.name)).unwrap()
    }

    async fn asks(&self, i: usize, path: &str, mut body: Value) -> Value {
        let server = self.server(i);
        body["server"] = json!(server.as_str());
        let keys = ServerKeys { auth: self.state.server_keys.as_ref() };
        let key = format!("Bearer {}", keys.issue(&self.id(), &server));
        let path = format!("/v1/agent/{path}");
        let sent =
            send(&self.app, Method::POST, &path, &[(header::AUTHORIZATION, key.as_str())], Some(body)).await;
        assert_eq!(sent.status, StatusCode::OK, "{path}: {}", String::from_utf8_lossy(&sent.body));
        serde_json::from_slice(&sent.body).unwrap()
    }

    /// The job its server `i` is given as it asks for work.
    async fn claims(&self, i: usize) -> Option<Value> {
        self.claims_saying(i, json!({})).await
    }

    /// The same, as it says `more` of itself.
    async fn claims_saying(&self, i: usize, more: Value) -> Option<Value> {
        let mut hello = json!({"memory_mb": self.memory_mb, "arch": "x86_64", "builds_ahead": true});
        hello.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        self.asks(i, "claim", hello).await.get("job").cloned()
    }

    async fn ends(&self, i: usize, job: &Value) {
        let well = json!({"succeeded": true, "commit": "0123456789abcdef0123456789abcdef01234567"});
        self.asks(i, &format!("jobs/{}/report", job["id"].as_str().unwrap()), well).await;
    }

    /// Its project `app`, a deploy of which waits.
    async fn waits(&self, app: &str) -> Project {
        let its = self.makes(app).await;
        self.deploys(&its).await;
        its
    }

    /// Its project `app`.
    async fn makes(&self, app: &str) -> Project {
        let id = format!("prj_{}_{app}", self.name);
        let its = project(&id, self.id().as_str(), app);
        let its = Project { repo: RepoRef::parse(&format!("{}/{app}", self.name)).unwrap(), ..its };
        self.state.projects.create(its.clone()).await.unwrap();
        its
    }

    async fn deploys(&self, its: &Project) {
        self.state.builds().deploy(its, "main", None).await.unwrap();
    }

    /// The same, placed on its first server.
    async fn stays(&self, app: &str) -> Project {
        let its = self.places(app).await;
        self.deploys(&its).await;
        its
    }

    /// Its project `app`, placed on its first server.
    async fn places(&self, app: &str) -> Project {
        let its = self.makes(app).await;
        let on = Placement {
            project: its.id.clone(),
            environment: EnvTarget::Production,
            server: self.server(1),
            memory_mb: 512,
            placed_at: self.state.clock.now(),
        };
        assert!(self.state.servers.place(on).await.unwrap().is_some());
        its
    }

    /// The same, booked to move to its second server, with nothing routed yet.
    async fn moves(&self, app: &str) -> Project {
        let (its, now) = (self.stays(app).await, self.state.clock.now());
        let booking = Move {
            id: MoveId::parse(&format!("mov_{}_{app}", self.name)).unwrap(),
            team: self.id(),
            project: its.id.clone(),
            environment: EnvTarget::Production,
            from: self.server(1),
            to: self.server(2),
            memory_mb: 512,
            phase: MovePhase::Booked,
            cause: MoveCause::Drain,
            booked_at: now,
            changed_at: now,
            names_at: None,
            led_at: None,
            why: None,
        };
        assert!(self.state.servers.book(booking).await.unwrap());
        its
    }

    async fn labels(&self, i: usize, labels: &str) {
        let labels = ServerLabel::parse_set(labels).unwrap();
        assert!(self.state.servers.label(&self.id(), &self.server(i), labels).await.unwrap());
    }
}

/// The other team is far bigger, and its deploys are the older ones: weighed or asked for by all, it would be given the
/// first team's new app, which none of its servers asks for, and its own builds would go to the first team's servers.
#[tokio::test]
async fn each_of_two_teams_builds_its_own_new_app_and_its_own_moving_one_where_that_goes() {
    let state = plane(&new_database("claim_two_teams").await).await;
    let theirs = Team::of(&state, "hubot", 65_536).await;
    let ours = Team::of(&state, "octocat", 4_096).await;
    for team in [&theirs, &ours] {
        team.moves("moving").await;
        team.waits("new").await;
    }
    let mut built = BTreeMap::new();
    for team in [&ours, &theirs] {
        for i in [1, 2] {
            let job = team.claims(i).await.unwrap_or_else(|| panic!("{} is given nothing", team.server(i)));
            assert_eq!(job["work"]["ahead"], Value::Null, "{job}");
            built.insert(team.server(i).to_string(), job["work"]["repo"].as_str().unwrap().to_owned());
        }
    }
    let own = [
        ("srv_hubot_1", "hubot/new"),
        ("srv_hubot_2", "hubot/moving"),
        ("srv_octocat_1", "octocat/new"),
        ("srv_octocat_2", "octocat/moving"),
    ];
    assert_eq!(built, own.map(|(server, repo)| (server.to_owned(), repo.to_owned())).into());
    let placed = state.servers.placements().await.unwrap();
    let own = |on: &Placement| on.project.as_str().split('_').nth(1) == on.server.as_str().split('_').nth(1);
    assert!(placed.len() == 4 && placed.iter().all(own), "{placed:?}");
}

/// How the look at what is set aside for the app of a build begins, as it is handed out (`FigureStore::hand_memory`): one
/// app's placement and move, by its project, which the relay's first words of it stop short of.
const OF_ONE_APP: &str = "SELECT p.server, p.memory_mb, (SELECT to_server FROM moves W";

/// How the look at whether one server may retire begins (`ServerStore::retire`): whether anything is on it, which is one
/// yes or no about that server, though of its moves the phase is asked first.
const OF_ONE_SERVER: &str = "SELECT EXISTS (SELECT 1 FROM placements WHERE server = $1) O";

/// How the two looks at one app and the servers it goes between begin, as its move is booked (`MoveStore::book`): what is
/// set aside for it where it is placed, and whether it or either server moves already, of which the phase is asked first.
const OF_ONE_BOOKING: [&str; 2] = [
    "SELECT p.memory_mb, t.takes_memory FROM placements p JOIN se",
    "SELECT EXISTS (SELECT 1 FROM moves WHERE (phase IN ('booked'",
];

/// The tables of what is placed, spread and moving that were read since `relay` was last taken from, each by a team, its
/// projects or one server, or one move by its id.
fn read_by_team(relay: &Relay, when: &str) -> BTreeSet<&'static str> {
    let mut read = BTreeSet::new();
    for trip in relay.take().trips {
        let Trip::Ran(words) = trip else { continue };
        let mut of_one = OF_ONE_BOOKING.into_iter().chain([OF_ONE_APP, OF_ONE_SERVER]);
        if of_one.any(|begins| words.starts_with(begins)) {
            continue;
        }
        for table in ["placements", "spreads", "moves"] {
            let Some((_, which)) = words.split_once(&format!(" FROM {table} ")) else { continue };
            let own = ["team", "project", "server", "from_server", "id"].map(|by| format!("WHERE {by} = "));
            assert!(
                own.iter().any(|by| which.starts_with(by)),
                "{when}, every team's {table} are read: {words}"
            );
            read.insert(table);
        }
    }
    read
}

#[tokio::test]
async fn no_statement_of_a_claim_reads_what_every_team_has_placed_spread_or_moving() {
    let database = new_database("claim_own_rows").await;
    let relay = Relay::to(&database).await;
    let state = plane(&relay.url).await;
    let theirs = Team::of(&state, "hubot", 4_096).await;
    theirs.moves("moving").await;
    let ours = Team::of(&state, "octocat", 4_096).await;
    let none = BTreeSet::new();
    let claims = async |i: usize, when: &str| {
        relay.take();
        let job = ours.claims(i).await;
        (job, read_by_team(&relay, when))
    };

    assert_eq!(claims(1, "with an empty queue").await, (None, none));

    let moving = ours.moves("moving").await;
    // Its team's moves are in what the look read of the team, in one statement. Where the app is now is asked once more.
    let (job, read) = claims(1, "with an app that moves away").await;
    assert_eq!((job, read), (None, BTreeSet::from(["placements"])));
    let (job, _) = claims(2, "with an app that moves here").await;
    let arrives = job.unwrap();
    ours.ends(2, &arrives).await;

    ours.waits("new").await;
    let (job, read) = claims(1, "with a new app").await;
    assert_eq!(read, BTreeSet::from(["placements", "spreads", "moves"]));
    ours.ends(1, &job.unwrap()).await;

    let stays = ours.stays("stays").await;
    assert_eq!(claims(2, "with a build for another server").await.0, None);
    let (at_work, _) = claims(1, "with a build for this server").await;
    assert_eq!(at_work.as_ref().unwrap()["work"]["repo"], "octocat/stays");

    // Another deploy waits for the server at work: the idle one builds it ahead.
    ours.stays("next").await;
    let (ahead, _) = claims(2, "with a build to make ahead for a server at work").await;
    let ahead = ahead.unwrap();
    assert_eq!((&ahead["work"]["ahead"], &ahead["work"]["repo"]), (&json!(true), &json!("octocat/next")));
    ours.ends(2, &ahead).await;
    ours.ends(1, &at_work.unwrap()).await;
    let (built, _) = claims(1, "with a build made ahead").await;
    ours.ends(1, &built.unwrap()).await;

    // A server without `build` queues its builds for one that has it.
    ours.labels(1, "prod,preview").await;
    ours.deploys(&stays).await;
    assert_eq!(claims(1, "with a build to hand over").await.0, None);
    let (ahead, _) = claims(2, "with a build that was handed over").await;
    assert_eq!(ahead.unwrap()["work"]["ahead"], true);
    // Whoever built it went quiet for the last time: whether the app's server builds it itself is asked.
    run(&database, "UPDATE jobs SET lease_until = 1, attempts = max_attempts WHERE state = 'leased'").await;
    let (_, read) = claims(2, "with a build ahead that nobody finished").await;
    assert_eq!(read, BTreeSet::from(["placements", "moves"]));

    // The server an app moves to lacks its build, and its agent is too old for what that build asks: the claim itself
    // ends the build, and the move with it.
    let dockerfile = [(BuildSetting::Dockerfile, "ci/Dockerfile")];
    state.projects().set_build(&ours.id(), "moving", &dockerfile).await.unwrap();
    let missing = json!([{"project": moving.id.as_str(), "revision": arrives["work"]["revision"]}]);
    relay.take();
    let too_old = json!({"version": "0.1.1", "folder": "folder_2", "missing": missing});
    assert_eq!(ours.claims_saying(2, too_old).await, None);
    let read = read_by_team(&relay, "with a build again for a move that is refused");
    assert_eq!(read, BTreeSet::from(["placements", "spreads", "moves"]));
    let over = state.servers.find_move(&MoveId::parse("mov_octocat_moving").unwrap()).await.unwrap().unwrap();
    assert!(
        over.phase == MovePhase::Cancelled && over.why.as_ref().unwrap().contains("is 0.1.1"),
        "{over:?}"
    );
}

/// A build made ahead begins its deploy, which the team's webhook is told as it is handed out (decision 0236).
#[tokio::test]
async fn a_claim_that_begins_a_build_ahead_makes_as_many_statements_for_fifty_apps_as_for_one() {
    let relay = Relay::to(&new_database("claim_ahead_told").await).await;
    let state = plane(&relay.url).await;
    let ours = Team::of(&state, "octocat", 65_536).await;
    ours.labels(1, "prod,preview").await;
    let started = [WebhookEventType::DeployStarted];
    let hook = state.hooks().create(&ours.id(), "https://hooks.example.com/weft", &started, true).await;
    let hook = hook.unwrap().endpoint.id;
    let app = ours.stays("app").await;
    let begins = async || {
        for _ in 0..MOST_CALLS {
            assert_eq!(ours.claims(1).await, None, "it waits for a build server");
            relay.take();
            let ahead = ours.claims(2).await.unwrap();
            let made = relay.take();
            assert_eq!(ahead["work"]["ahead"], true, "{ahead}");
            ours.ends(2, &ahead).await;
            let own = ours.claims(1).await.unwrap();
            ours.ends(1, &own).await;
            ours.deploys(&app).await;
            if !made.prepares() {
                return made.trips;
            }
        }
        panic!("still prepares a statement after {MOST_CALLS} times");
    };
    let one = begins().await;
    let told = state.hooks().deliveries(&ours.id(), &hook).await.unwrap().len();
    assert!(told > 0, "each was told of as it began");
    for i in 1..50 {
        ours.places(&format!("other-{i}")).await;
    }
    assert_eq!(begins().await, one);
}
