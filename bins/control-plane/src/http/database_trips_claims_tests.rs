//! What a server's claim costs, now that a build is handed out with what is set aside for its app (decision 0257):
//! one read of all a job is told of, and none for a claim with nothing to do, which comes every few seconds. And what
//! asking whether the server sends Weft's own lines costs: one read, where the control plane sends its own, or none. And
//! what the plan costs where the control plane bills: one read of the team's, however many of its deploys wait. And what
//! the builds a server lacks cost: as much for fifty as for one, and a transaction only for each not queued yet.

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use weft_adapter_fakes::{FakeStripe, PLAN_PRICE};
use weft_domain::{
    AgentReport, EnvTarget, Placement, PlanStanding, ProjectId, RevisionStatus, ServerId, TeamBilling,
    TeamId, Timestamp,
};
use weft_ports::{
    BillingStore as _, DeploymentStore as _, JobQueue as _, ProjectStore as _, ServerStore as _,
};
use weft_testkit::{deployment_store::revision, project_store::project};

use super::super::billing::tests::SECRET;
use super::super::job_details_teams_tests as details;
use super::super::session_tests::send;
use super::super::tests::{AGENT_TOKEN, TOKEN, state};
use super::MOST_CALLS;
use super::relay::{Counted, Relay, Trip, new_database, run};
use super::teams::plane;
use crate::http::router;
use crate::server_lines::ServerLines;
use crate::state::{AppState, Postgres};

#[path = "database_trips_claims_asides_tests.rs"]
mod asides;
#[path = "database_trips_led_tests.rs"]
mod led;
#[path = "database_trips_moves_tests.rs"]
mod moves;
#[path = "database_trips_claims_teams_tests.rs"]
mod own_team;
#[path = "database_trips_claims_unread_tests.rs"]
mod unread;

async fn ask(app: &Router, path: &str, body: Value) -> Value {
    let token = if path.starts_with("/v1/agent/") { AGENT_TOKEN } else { TOKEN };
    let bearer = format!("Bearer {token}");
    let sent = send(app, Method::POST, path, &[(header::AUTHORIZATION, bearer.as_str())], Some(body)).await;
    assert!(sent.status.is_success(), "{path}: {}", String::from_utf8_lossy(&sent.body));
    serde_json::from_slice(&sent.body).unwrap()
}

/// Which of the tables that say what is set aside `made` read, in turn, after its last read of `after`.
fn placing(made: &Counted, after: &str) -> Vec<&'static str> {
    let reads = |trip: &Trip, table: &str| matches!(trip, Trip::Ran(words) if words.contains(&format!(" FROM {table} ")));
    let from = made.trips.iter().rposition(|trip| reads(trip, after)).map_or(0, |at| at + 1);
    let of = |trip| ["spreads", "placements", "moves"].into_iter().find(|table| reads(trip, table));
    made.trips.iter().skip(from).filter_map(of).collect()
}

/// How many times `made` read all that a job is told of, in the one statement that ends with its folder.
fn told(made: &Counted) -> usize {
    made.trips
        .iter()
        .filter(|trip| matches!(trip, Trip::Ran(words) if words.contains(" FROM uploads ")))
        .count()
}

/// Its app's memory among it, also where the claim itself placed the app.
#[tokio::test]
async fn postgres_hands_out_each_job_as_the_stores_in_memory_do_to_two_teams_with_projects_of_the_same_names()
{
    let alike = state();
    let mut kept = plane(&new_database("claim_jobs").await).await;
    (kept.domains, kept.public_url) = (alike.domains.clone(), alike.public_url.clone());
    let (kept, memory) = (details::plane(kept), details::plane(alike));
    for login in ["octocat", "hubot"] {
        assert_eq!(details::handed(&kept, login).await, details::handed(&memory, login).await);
    }
}

#[tokio::test]
async fn a_claim_reads_what_is_set_aside_only_as_it_hands_a_build_out() {
    let relay = Relay::to(&new_database("claims").await).await;
    let app = router(plane(&relay.url).await);
    let claim = async || {
        relay.take();
        let hello = json!({"server": "srv_1", "memory_mb": 65536});
        let answer = ask(&app, "/v1/agent/claim", hello).await;
        (answer, relay.take())
    };
    claim().await;
    ask(&app, "/v1/projects", json!({"name": "shop", "repo": "acme/shop"})).await;
    for _ in 0..MOST_CALLS {
        let (none, idle) = claim().await;
        assert_eq!(none, json!({}));
        ask(&app, "/v1/projects/shop/deployments", json!({})).await;
        let (given, giving) = claim().await;
        assert_eq!(given["job"]["work"]["memory_mb"], 512, "{given}");
        let report = format!("/v1/agent/jobs/{}/report", given["job"]["id"].as_str().unwrap());
        ask(&app, &report, json!({"server": "srv_1", "succeeded": true})).await;
        if idle.prepares() || giving.prepares() {
            continue;
        }
        assert_eq!((placing(&idle, ""), told(&idle)), (vec![], 0), "{idle:?}");
        // Choosing the build reads the placements too, and comes before the job is put together: the claim may place the
        // app, whose figure the job says. Nothing of where it is is read by itself after that.
        assert_eq!((placing(&giving, "uploads"), told(&giving)), (vec![], 1), "{giving:?}");
        return;
    }
    panic!("still prepares a statement after {MOST_CALLS} times");
}

/// The reads of the switch that says whether Weft's own lines may be taken from a server, among `made`.
fn of_the_switch(made: &Counted) -> usize {
    made.trips.iter().filter(|trip| matches!(trip, Trip::Ran(words) if words.contains("sends_lines"))).count()
}

#[tokio::test]
async fn a_claim_asks_once_whether_its_server_sends_lines_and_only_where_the_control_plane_sends_its_own() {
    let relay = Relay::to(&new_database("claim_lines").await).await;
    let off = plane(&relay.url).await;
    let on = off.clone().with_server_lines(ServerLines::taken_from(tracing::Level::WARN).0);
    let mut made = Vec::new();
    for app in [router(off), router(on)] {
        for hello in [json!({"server": "srv_1"}), json!({"server": "srv_1", "routes_unread": "it is torn"})] {
            relay.take();
            assert_eq!(ask(&app, "/v1/agent/claim", hello).await, json!({}));
            made.push(of_the_switch(&relay.take()));
        }
    }
    assert_eq!(made, [0, 0, 1, 1]);
}

/// How many of `made` read a team's billing, a project by its id, and a team's projects.
fn of_the_plan(made: &Counted) -> [usize; 3] {
    [" FROM billing WHERE team ", " FROM projects WHERE id ", " FROM projects WHERE team "].map(|read| {
        made.trips.iter().filter(|trip| matches!(trip, Trip::Ran(words) if words.contains(read))).count()
    })
}

#[tokio::test]
async fn a_claim_reads_its_teams_plan_once_however_many_deploys_wait_and_not_at_all_while_none_does() {
    let relay = Relay::to(&new_database("claim_plan").await).await;
    let state = plane(&relay.url).await.with_stripe(Arc::new(FakeStripe::default()), SECRET, PLAN_PRICE);
    let billing = state.billing.clone();
    let app = router(state);
    // Too small for any app, so that every deploy waits on, and the claim finds by its look and three reads more that none
    // is its server's (decision 0043).
    let claim = async || {
        relay.take();
        assert_eq!(ask(&app, "/v1/agent/claim", json!({"server": "srv_1", "memory_mb": 1})).await, json!({}));
        of_the_plan(&relay.take())
    };
    ask(&app, "/v1/projects", json!({"name": "shop", "repo": "acme/shop"})).await;
    // The look has the team's projects with the rest. With no plan on they are read once more, for what is live.
    assert_eq!(claim().await, [0, 0, 0], "nothing waits");
    let mut waiting = 0;
    for many in [1, 20] {
        while waiting < many {
            let branch = json!({"branch": format!("feature/{waiting}")});
            ask(&app, "/v1/projects/shop/deployments", branch).await;
            waiting += 1;
        }
        for (standing, made) in [(PlanStanding::Active, [1, 0, 0]), (PlanStanding::None, [1, 0, 1])] {
            let team = TeamBilling { standing, ..TeamBilling::new(TeamId::first()) };
            let lock = billing.lock_billing(&team.team).await.unwrap();
            billing.save_billing(&lock, &team).await.unwrap();
            billing.unlock_billing(lock).await;
            assert_eq!(claim().await, made, "{many} wait, and the plan is {}", standing.as_str());
        }
        // One with room for them is handed a build by what that look read. The plan is judged again as it goes live.
        relay.take();
        ask(&app, "/v1/agent/claim", json!({"server": "srv_2", "memory_mb": 65536})).await;
        assert_eq!(of_the_plan(&relay.take())[0], 1, "{many} wait");
    }
}

/// The switch alone cannot be read here: its column is gone from under the control plane.
#[tokio::test]
async fn a_job_is_handed_out_though_the_switch_cannot_be_read() {
    let database = new_database("claim_unread_switch").await;
    let state = plane(&database).await.with_server_lines(ServerLines::taken_from(tracing::Level::WARN).0);
    let servers = state.servers.clone();
    let app = router(state);
    let hello = json!({"server": "srv_1", "memory_mb": 65536});
    ask(&app, "/v1/agent/claim", hello.clone()).await;
    let (team, server) = (TeamId::first(), ServerId::parse("srv_1").unwrap());
    assert!(servers.send_lines(&team, &server, true).await.unwrap());
    assert_eq!(ask(&app, "/v1/agent/claim", hello.clone()).await, json!({"lines_from": "warn"}));

    run(&database, "ALTER TABLE servers RENAME COLUMN sends_lines TO gone").await;
    assert!(servers.sending_lines(&team).await.is_err());
    assert_eq!(ask(&app, "/v1/agent/claim", hello.clone()).await, json!({}));
    ask(&app, "/v1/projects", json!({"name": "shop", "repo": "acme/shop"})).await;
    ask(&app, "/v1/projects/shop/deployments", json!({})).await;
    let given = ask(&app, "/v1/agent/claim", hello).await;
    assert_eq!((given["job"].is_object(), given.get("lines_from")), (true, None), "{given}");
}

/// What only the switch lets through is refused, as any call is whose store is away.
#[tokio::test]
async fn a_batch_of_lines_is_refused_while_the_switch_cannot_be_read() {
    let database = new_database("lines_unread_switch").await;
    let (lines, mut kept) = ServerLines::taken_from(tracing::Level::WARN);
    let state = plane(&database).await.with_server_lines(lines);
    let servers = state.servers.clone();
    let app = router(state);
    ask(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    let (team, server) = (TeamId::first(), ServerId::parse("srv_1").unwrap());
    assert!(servers.send_lines(&team, &server, true).await.unwrap());
    let line = json!({"at": 1, "level": "warn", "module": "weft_agent", "message": "a warning"});
    let batch = json!({"server": "srv_1", "program": "agent", "release": "0.1.14", "lines": [line]});
    assert_eq!(ask(&app, "/v1/agent/weft-lines", batch.clone()).await, json!({"lines_from": "warn"}));
    assert!(kept.lines.try_recv().is_ok());

    run(&database, "ALTER TABLE servers RENAME COLUMN sends_lines TO gone").await;
    let bearer = format!("Bearer {AGENT_TOKEN}");
    let headers = [(header::AUTHORIZATION, bearer.as_str())];
    let sent = send(&app, Method::POST, "/v1/agent/weft-lines", &headers, Some(batch)).await;
    assert_eq!(sent.status, StatusCode::SERVICE_UNAVAILABLE, "{:?}", sent.body);
    assert!(kept.lines.try_recv().is_err(), "nothing is passed on");
}

/// Fifty apps of the first team, each live on the server `on`: the names by which a server says it lacks their builds.
async fn fifty_apps_on(state: &AppState<Postgres>, on: &str) -> Vec<Value> {
    let (team, server, now) = (TeamId::first(), ServerId::parse(on).unwrap(), Timestamp::from_millis(1));
    let report = AgentReport::new("0.3.0", Some(65_536));
    assert!(state.servers.seen(&server, &team, &report, now).await.unwrap());
    let mut names = Vec::new();
    for i in 0..50 {
        let (its, id) =
            (project(&format!("prj_{i}"), team.as_str(), &format!("app-{i}")), format!("rev_{i}"));
        let placement = Placement {
            project: its.id.clone(),
            environment: EnvTarget::Production,
            server: server.clone(),
            memory_mb: 512,
            placed_at: now,
        };
        names.push(json!({"project": its.id.as_str(), "revision": id}));
        let live = revision(&id, its.id.as_str(), RevisionStatus::Ready, 1);
        state.projects.create(its).await.unwrap();
        state.deployments.add_revision(live).await.unwrap();
        assert!(state.servers.place(placement).await.unwrap().is_some());
    }
    names
}

#[tokio::test]
async fn a_claim_finds_which_builds_a_server_may_build_again_in_as_many_statements_for_fifty_as_for_one() {
    let database = new_database("claim_missing").await;
    let relay = Relay::to(&database).await;
    let state = plane(&relay.url).await;
    let names = fifty_apps_on(&state, "srv_2").await;
    let app = router(state.clone());
    let claim = async |missing: &[Value]| {
        for _ in 0..MOST_CALLS {
            relay.take();
            let hello = json!({"server": "srv_1", "folder": "folder_1", "missing": missing});
            assert_eq!(ask(&app, "/v1/agent/claim", hello).await, json!({}), "they run on srv_2");
            let made = relay.take();
            if !made.prepares() {
                return made;
            }
        }
        panic!("still prepares a statement after {MOST_CALLS} times");
    };
    let (none, one, fifty) = (claim(&[]).await, claim(&names[..1]).await, claim(&names).await);
    assert_eq!(placing(&none, ""), [""; 0], "{none:?}");
    assert_eq!(placing(&one, ""), ["spreads", "placements", "moves"], "{one:?}");
    assert_eq!(fifty.trips, one.trips);
    // A production placed nowhere is placed first, on srv_2, as srv_1 has no room: that one alone reads more. Only a
    // server that is online is given an app, so srv_2 says now that it is there.
    let (team, srv_2) = (TeamId::first(), ServerId::parse("srv_2").unwrap());
    let report = AgentReport::new("0.3.0", Some(65_536));
    assert!(state.servers.seen(&srv_2, &team, &report, state.clock.now()).await.unwrap());
    let placing_first = async |missing: &[Value]| {
        for _ in 0..MOST_CALLS {
            run(&database, "DELETE FROM placements WHERE project = 'prj_0'").await;
            relay.take();
            let hello = json!({"server": "srv_1", "memory_mb": 1, "folder": "folder_1", "missing": missing});
            assert_eq!(ask(&app, "/v1/agent/claim", hello).await, json!({}));
            let made = relay.take();
            let placed = state.servers.placements_of(&[ProjectId::parse("prj_0").unwrap()]).await.unwrap();
            let on: Vec<&str> = placed.iter().map(|placement| placement.server.as_str()).collect();
            assert_eq!(on, ["srv_2"], "{} named", missing.len());
            if !made.prepares() {
                return made;
            }
        }
        panic!("still prepares a statement after {MOST_CALLS} times");
    };
    let (one, fifty) = (placing_first(&names[..1]).await, placing_first(&names).await);
    assert!(placing(&one, "").len() > 3, "{one:?}");
    assert_eq!(fifty.trips, one.trips);
}

/// How many of `made` begin a transaction.
fn transactions(made: &Counted) -> usize {
    made.trips.iter().filter(|trip| matches!(trip, Trip::Ran(words) if words.starts_with("BEGIN"))).count()
}

/// Each claim here hands one build out, which takes a transaction of its own whatever the server lacks.
#[tokio::test]
async fn a_claim_that_names_builds_queued_already_makes_as_many_statements_for_fifty_as_for_one() {
    let relay = Relay::to(&new_database("claim_queued").await).await;
    let state = plane(&relay.url).await;
    let names = fifty_apps_on(&state, "srv_1").await;
    let app = router(state.clone());
    let once = async |missing: &[Value]| {
        relay.take();
        let hello = json!({"server": "srv_1", "folder": "folder_1", "missing": missing});
        let given = ask(&app, "/v1/agent/claim", hello).await;
        assert!(given["job"].is_object(), "{given}");
        relay.take()
    };
    let claim = async |missing: &[Value]| {
        for _ in 0..MOST_CALLS {
            let made = once(missing).await;
            if !made.prepares() {
                return made;
            }
        }
        panic!("still prepares a statement after {MOST_CALLS} times");
    };
    let queued = async || {
        let ours = state.projects().list(&TeamId::first()).await.unwrap();
        let ours: Vec<_> = ours.into_iter().map(|project| project.id).collect();
        let now = state.clock.now();
        state.jobs.waiting(&ours, now).await.unwrap().len()
            + state.jobs.leased(&ours, now).await.unwrap().len()
    };
    let all_but_the_last = claim(&names[..49]).await;
    assert_eq!(queued().await, 49);
    let last = once(&names).await;
    assert_eq!(queued().await, 50);
    let (none, one, fifty) = (claim(&[]).await, claim(&names[..1]).await, claim(&names).await);
    assert_eq!(queued().await, 50);
    assert_eq!(fifty.trips, one.trips);
    let own = transactions(&none);
    assert_eq!([&all_but_the_last, &one, &fifty].map(transactions), [own; 3], "{one:?}");
    assert_eq!(transactions(&last), own + 1, "the last alone is put in the queue: {last:?}");
}

/// The queue can be read here, and what holds a build to one at a time cannot: its column is gone from under the
/// control plane.
#[tokio::test]
async fn a_claim_that_cannot_ask_which_builds_are_queued_is_refused_as_when_the_queue_is_away() {
    let database = new_database("claim_unread_queue").await;
    let state = plane(&database).await;
    let names = fifty_apps_on(&state, "srv_1").await;
    let app = router(state);
    let bearer = format!("Bearer {AGENT_TOKEN}");
    let headers = [(header::AUTHORIZATION, bearer.as_str())];
    run(&database, "ALTER TABLE jobs RENAME COLUMN pending_key TO gone").await;
    let hello = json!({"server": "srv_1", "folder": "folder_1"});
    assert_eq!(ask(&app, "/v1/agent/claim", hello.clone()).await, json!({}));
    let mut lacking = hello;
    lacking["missing"] = json!(names);
    let sent = send(&app, Method::POST, "/v1/agent/claim", &headers, Some(lacking)).await;
    assert_eq!(sent.status, StatusCode::SERVICE_UNAVAILABLE, "{}", String::from_utf8_lossy(&sent.body));
}

/// `specs/tla/Rebuild.tla`: a build is queued once for a folder, however many ask at once (`RebuildMC.must-fail-twice.cfg`
/// is a queue that does not hold that), and `specs/tla/Placement.tla`: for the server its app is placed on alone.
#[tokio::test]
async fn two_claims_at_once_that_name_the_same_fifty_builds_queue_each_once() {
    let state = plane(&new_database("claim_twice").await).await;
    let names = fifty_apps_on(&state, "srv_1").await;
    let app = router(state.clone());
    let claim = |server: &str| {
        let hello = json!({"server": server, "memory_mb": 65536, "folder": "folder_1", "missing": names});
        ask(&app, "/v1/agent/claim", hello)
    };
    assert_eq!(claim("srv_2").await, json!({}), "none is placed on it");
    tokio::join!(claim("srv_1"), claim("srv_1"));

    let ours = state.projects().list(&TeamId::first()).await.unwrap();
    let ours: Vec<_> = ours.into_iter().map(|project| project.id).collect();
    let (now, on) = (state.clock.now(), ServerId::parse("srv_1").unwrap());
    let mut queued = state.jobs.waiting(&ours, now).await.unwrap();
    queued.extend(state.jobs.leased(&ours, now).await.unwrap());
    assert!(queued.iter().all(|job| job.kind.only_for() == Some(&on)), "{queued:?}");
    let mut builds: Vec<&str> = queued.iter().map(|job| job.kind.revision().as_str()).collect();
    builds.sort_unstable();
    let mut each_once: Vec<&str> = names.iter().map(|name| name["revision"].as_str().unwrap()).collect();
    each_once.sort_unstable();
    assert_eq!(builds, each_once);
}
