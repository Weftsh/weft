//! What each call a server repeats costs the database, held to its numbers as the dashboard's calls are. Every server
//! makes these every few seconds or minutes, asked for or not, so what they cost is what a control plane's few
//! connections are busy with while nobody does anything. A connection is busy for each statement (a `BEGIN` and a
//! `COMMIT` too) and for each ping it is given back with (decision 0244), so both are counted.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::http::{Method as Verb, StatusCode, header};
use serde_json::{Value, json};
use weft_adapter_fakes::{FakeStripe, MemoryDns, PLAN_PRICE};
use weft_adapter_postgres::Shares;
use weft_contracts::weft_lines::WEFT_LINES_ROUTE;
use weft_contracts::{AGENT_ROUTES, Method, VERSION};
use weft_domain::{
    MinuteTotals, PlanStanding, ProjectId, RevisionId, RevisionStatus, Rollout, ServerId, Stage, TeamBilling,
    TeamId,
};
use weft_ports::{DiskWriteStore, MINUTE_MS, RolloutStore, ServerStore};

use super::super::billing::tests::SECRET;
use super::super::session_tests::send;
use super::relay::{Counted, Relay, Trip, new_database, run};
use super::{teams, verdict_in};
use crate::http::router;
use crate::names::publish_once;
use crate::state::{AppState, Postgres};

type Route = (Method, &'static str);

/// The statements a call makes, and the pings.
type Cost = (usize, usize);

/// A call by what it is, its route, and what it costs a small team and a large one.
type Call = (&'static str, Route, Cost, Cost);

/// The server that calls: `teams::PROJECT`'s production is on it.
const SERVER: &str = "srv_octocat_0";

const CLAIM: Route = (Method::Post, "/v1/agent/claim");
const DELIVERIES: Route = (Method::Post, "/v1/agent/deliveries/claim");

/// The claim an idle server has held, but for the hours in which a release goes out to the servers.
const HELD: &str = "a held claim";
/// The claim that is held while a build of the team waits that its server cannot take.
const WHILE_ONE_WAITS: &str = "a claim held while a build waits";
/// The same where the control plane bills, and the team's plan is on.
const WHILE_ONE_WAITS_BILLED: &str = "the same with a plan on";
/// Log lines of each app and of its build, which are kept a second time with their deployment.
const LINES_OF_BUILDS: &str = "log lines, of builds too";
/// How many builds wait during each of the two: as many cost what one does.
const WAITING: [usize; 2] = [1, 20];

/// Each call a server repeats, with what it costs for a team of 1 server and 1 project, and of 50 and 50. A report names
/// every app of the team, and is kept in as many statements for fifty as for one.
///
/// Of what a held claim costs, one statement is its look, one its key's check and one the switch for log lines. The other
/// two are the heartbeat and the agent's release, and while that goes out in stages, as in every row but `HELD`'s, a third
/// is the fleet it goes to. While a build waits that is not its server's to take, two reads more say so, and a third what
/// the team's plan is.
const AGENT_CALLS: [Call; 15] = [
    ("the routing table", (Method::Get, "/v1/agent/routes"), (2, 2), (2, 2)),
    (HELD, CLAIM, (5, 5), (5, 5)),
    ("the same while a release goes out", CLAIM, (6, 6), (6, 6)),
    (WHILE_ONE_WAITS, CLAIM, (8, 8), (8, 8)),
    (WHILE_ONE_WAITS_BILLED, CLAIM, (9, 9), (9, 9)),
    ("a held deliveries claim", DELIVERIES, (2, 2), (2, 2)),
    ("the apps' states", weft_contracts::APPS_ROUTE, (10, 7), (10, 7)),
    ("metrics", (Method::Post, "/v1/agent/metrics"), (7, 5), (7, 5)),
    ("disk", (Method::Post, "/v1/agent/disk"), (7, 5), (7, 5)),
    ("log lines", (Method::Post, "/v1/agent/logs"), (6, 4), (6, 4)),
    (LINES_OF_BUILDS, (Method::Post, "/v1/agent/logs"), (9, 4), (9, 4)),
    ("hygiene", weft_contracts::HYGIENE_ROUTE, (6, 3), (6, 3)),
    ("which builds are gone", weft_contracts::gone_builds::GONE_BUILDS_ROUTE, (3, 3), (3, 3)),
    ("the team's bucket", (Method::Get, "/v1/agent/storage"), (2, 2), (2, 2)),
    ("Weft's own lines", WEFT_LINES_ROUTE, (2, 2), (2, 2)),
];

/// What an idle server's turn costs, statements and pings together: a claim and a deliveries claim held until they run
/// out. Its table it reads only when a claim says that it changed (decision 0043). At 14, a hundred servers, which make
/// five turns a second, keep under five of a control plane's ten connections busy with the database 70 ms a trip away.
const IDLE_TURN: usize = 14;

/// The routes that need no number, and why.
const NOT_REPEATED: [(Route, &str); 8] = [
    ((Method::Post, "/v1/agent/jobs/{id}/renew"), "made only while a job of the server's runs"),
    ((Method::Post, "/v1/agent/jobs/{id}/report"), "made once a job, as it ends"),
    ((Method::Post, "/v1/agent/deliveries/{id}/report"), "made once each time a background job is delivered"),
    ((Method::Post, "/v1/agent/smoke-tests"), "made once a preview, as it goes live"),
    (weft_contracts::seals::SEAL_ROUTE, "made once an object kept in the team's bucket"),
    (weft_contracts::uploads::FETCH_ROUTE, "made once a build of a folder"),
    (weft_contracts::challenges::KEEP_ROUTE, "made once a challenge of a certificate's order"),
    (weft_contracts::challenges::TAKE_BACK_ROUTE, "made once a challenge of a certificate's order"),
];

#[tokio::test]
async fn each_call_a_server_repeats_makes_its_numbers_for_a_team_of_one() {
    hold(1, Duration::ZERO, |(_, _, one, _)| one).await;
}

/// What a call costs is its own, however late its connections are back: the pool opens another where none is.
#[tokio::test]
async fn a_database_that_answers_pings_late_changes_no_number() {
    hold(1, Duration::from_millis(10), |(_, _, one, _)| one).await;
}

#[tokio::test]
async fn each_call_a_server_repeats_makes_its_numbers_for_a_team_of_fifty() {
    hold(50, Duration::ZERO, |(_, _, _, fifty)| fifty).await;
}

/// The first app's measure is taken back before the last one's is refused.
#[tokio::test]
async fn a_report_of_disks_that_fails_half_way_is_answered_503_and_keeps_nothing() {
    let database = new_database("half_a_report").await;
    let state = teams::plane(&database).await;
    teams::two_teams(&state, 3).await;
    let (app, key) = (router(state.clone()), teams::key_of(&state, SERVER));
    let path = "/v1/agent/disk";
    let mut report = body(&state, "disk", path, "").await.unwrap();
    let projects: Vec<_> =
        report["apps"].as_array().unwrap().iter().map(|app| app["project"].clone()).collect();
    let sent = async |report: &Value| {
        send(&app, Verb::POST, path, &[(header::AUTHORIZATION, &key)], Some(report.clone())).await.status
    };
    let kept = async || {
        let mut kept = Vec::new();
        for project in &projects {
            let project = ProjectId::parse(project.as_str().unwrap()).unwrap();
            kept.push(state.disk_writes.read(&project, 0).await.unwrap());
        }
        kept
    };
    assert_eq!(sent(&report).await, StatusCode::OK);
    let before = kept().await;
    assert!(before.len() == 3 && before.iter().all(|measures| measures.len() == 1), "{before:?}");
    let refused = "ALTER TABLE disk_writes ADD CONSTRAINT refused CHECK (writes NOT LIKE '%:7,%') NOT VALID";
    run(&database, refused).await;
    report["apps"][0]["writes"] = json!({"files": 0, "bytes": 0});
    report["apps"][1]["writes"] = json!({"files": 2, "bytes": 2});
    report["apps"][2]["writes"] = json!({"files": 7, "bytes": 7});
    assert_eq!(sent(&report).await, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(kept().await, before);
}

#[test]
fn an_idle_turn_is_a_held_claim_and_a_held_deliveries_claim() {
    let [_, claim, _, _, _, deliveries, ..] = AGENT_CALLS;
    assert_eq!((claim.0, deliveries.1), (HELD, DELIVERIES));
    let turn = [claim, deliveries];
    let sum = |of: fn(Call) -> Cost| turn.map(of).iter().map(|(statements, pings)| statements + pings).sum();
    let (one, fifty): (usize, usize) = (sum(|call| call.2), sum(|call| call.3));
    assert_eq!((one, fifty), (IDLE_TURN, IDLE_TURN));
}

/// Those of `routes` with neither a number nor a reason to need none.
fn unnumbered(routes: &[Route]) -> Vec<String> {
    let numbered = |route: &Route| AGENT_CALLS.iter().any(|(_, of, ..)| of == route);
    let excused = |route: &Route| NOT_REPEATED.iter().any(|(of, _)| of == route);
    let without = routes.iter().filter(|route| !numbered(route) && !excused(route));
    without.map(|(method, path)| format!("{} {path}", method.as_str())).collect()
}

#[test]
fn every_route_of_an_agent_has_its_numbers_or_a_reason_to_need_none() {
    let without = unnumbered(AGENT_ROUTES);
    assert!(without.is_empty(), "give each a row in AGENT_CALLS, or a reason in NOT_REPEATED: {without:?}");
    let gone: Vec<_> = NOT_REPEATED.iter().filter(|(route, _)| !AGENT_ROUTES.contains(route)).collect();
    assert!(gone.is_empty(), "no agent calls these: take them out of NOT_REPEATED: {gone:?}");
}

#[test]
fn a_route_with_neither_is_named() {
    let made_up = (Method::Post, "/v1/agent/weather");
    assert_eq!(unnumbered(&[AGENT_ROUTES, &[made_up]].concat()), ["POST /v1/agent/weather"]);
}

/// Counts every call for a team of `size`, whose database answers each ping `late`, and says all that is wrong at once.
async fn hold(size: usize, late: Duration, numbers: fn(Call) -> Cost) {
    let database = new_database(&format!("agents_{size}")).await;
    let state = teams::plane(&database).await;
    teams::two_teams(&state, size).await;
    publish_once(&state, &MemoryDns::default(), false).await.unwrap();
    let nothing_waits = "DELETE FROM jobs; DELETE FROM background_jobs";
    run(&database, nothing_waits).await;
    let mut wrong = String::new();
    println!("a server of a team of {size}: statements and pings");
    let plan = TeamBilling {
        standing: PlanStanding::Active,
        ..TeamBilling::new(TeamId::parse("team_octocat").unwrap())
    };
    weft_testkit::billing_store::save(&*state.billing, &plan).await;
    for row in AGENT_CALLS {
        let ((call, route, ..), (statements, pings)) = (row, numbers(row));
        goes_out(&state, if call == HELD { Stage::All } else { Stage::Canary }).await;
        let waits = [WHILE_ONE_WAITS, WHILE_ONE_WAITS_BILLED].contains(&call);
        for many in if waits { &WAITING[..] } else { &[0] } {
            let waiting = previews_that_wait(&state, *many).await;
            let made = count(&database, size, late, call, route).await;
            if waits {
                still_wait(&state, &waiting).await;
                run(&database, nothing_waits).await;
            }
            println!("{call:>32} {:>3} {:>3}", made.trips.len(), made.pings);
            let name = format!("{call} ({}) of a team of {size}, {many} waiting", route.1);
            let counted =
                [("trips to the database", made.trips.len(), statements), ("pings", made.pings, pings)];
            wrong.extend(counted.into_iter().filter_map(|of| verdict_in("AGENT_CALLS", &name, of, &made)));
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// Puts the agents' release at `stage`: at the last, it has gone out.
async fn goes_out(state: &AppState<Postgres>, stage: Stage) {
    let revision = state.rollouts.current().await.unwrap().map(|(_, revision)| revision);
    let mut rollout = Rollout::new(&*state.release_version, teams::NOW / 1000);
    rollout.stage = stage;
    state.rollouts.save(&rollout, revision).await.unwrap();
}

/// Deploys `many` branches of `teams::PROJECT`, whose previews no server takes.
async fn previews_that_wait(state: &AppState<Postgres>, many: usize) -> Vec<RevisionId> {
    let team = TeamId::parse("team_octocat").unwrap();
    let project = state.projects().get(&team, teams::PROJECT).await.unwrap();
    let mut waiting = Vec::new();
    for i in 0..many {
        let (revision, _) =
            state.builds().deploy(&project, &format!("feature/waits-{i}"), None).await.unwrap();
        waiting.push(revision.id);
    }
    waiting
}

/// Without builds that wait to the end, `WHILE_ONE_WAITS` would be `a held claim` once more. One a server took is not
/// told here but by its answer, which is then not empty.
async fn still_wait(state: &AppState<Postgres>, builds: &[RevisionId]) {
    let team = TeamId::parse("team_octocat").unwrap();
    let project = state.projects().get(&team, teams::PROJECT).await.unwrap().id;
    let revisions = state.deployments().list(&project).await.unwrap().revisions;
    let waits = revisions.iter().filter(|r| builds.contains(&r.id) && r.status == RevisionStatus::Building);
    assert_eq!(waits.count(), builds.len(), "{WHILE_ONE_WAITS}: not all waited to the end: {revisions:?}");
}

/// What `call` costs srv_octocat_0, but for the statements a connection prepares as it first runs them: which one gets
/// which is chance, so no number of calls before is sure to have prepared them all. Counted until each connection is back
/// in the pool.
async fn count(database: &str, size: usize, late: Duration, call: &str, (method, path): Route) -> Counted {
    let relay = Relay::late(database, late).await;
    // One opened while a call waits is given back unused where another was back first, and its pings would be the call's.
    let shares = Shares::default().all_kept();
    let mut state = teams::hosted(&relay.url, shares).await;
    if call == WHILE_ONE_WAITS_BILLED {
        state = state.with_stripe(Arc::new(FakeStripe::default()), SECRET, PLAN_PRICE);
    }
    let (key, kept) = (teams::key_of(&state, SERVER), shares.kept());
    // Only a batch of Weft's own lines is from a server that is switched on: a claim of such a one is answered with more.
    let (team, server) = (TeamId::parse("team_octocat").unwrap(), ServerId::parse(SERVER).unwrap());
    assert!(state.servers.send_lines(&team, &server, path == WEFT_LINES_ROUTE.1).await.unwrap());
    let app = router(state.clone());
    let ask = async |body: &Option<Value>| {
        relay.all_given_back(kept).await;
        relay.take();
        let method = method.as_str().parse().unwrap();
        let sent = send(&app, method, path, &[(header::AUTHORIZATION, &key)], body.clone()).await;
        relay.all_given_back(kept).await;
        assert!(sent.status.is_success(), "{call}: {}", String::from_utf8_lossy(&sent.body));
        (serde_json::from_slice::<Value>(&sent.body).unwrap(), relay.take())
    };
    let table = send(&app, Verb::GET, "/v1/agent/routes", &[(header::AUTHORIZATION, &key)], None).await;
    let etag = table.headers[header::ETAG].to_str().unwrap();
    let body = body(&state, call, path, etag).await;
    // What only a control plane's first call reads is read by one before, which is not held for a second.
    let mut at_once = body.clone();
    let held = at_once.as_mut().is_some_and(|body| body.get("wait_seconds").is_some());
    if let Some(claim) = at_once.as_mut().filter(|_| held) {
        // One for work reads the table only while it may wait, and answers at once where that is not the one it names.
        let changed = if path == CLAIM.1 { ("routes", json!("another")) } else { ("wait_seconds", json!(0)) };
        claim[changed.0] = changed.1;
    }
    ask(&at_once).await;
    let began = Instant::now();
    let (answer, mut made) = ask(&body).await;
    assert!(!held || began.elapsed() >= Duration::from_secs(1), "{call} was not held");
    did_its_work(call, path, held, size, &answer);
    made.trips.retain(|trip| !matches!(trip, Trip::Prepared(_)));
    made
}

/// Holds `answer` to what a call that did all its work is told, of a team of `size`: one that was refused its work, or
/// a part of it, costs less.
fn did_its_work(call: &str, path: &str, held: bool, size: usize, answer: &Value) {
    if held {
        assert!(*answer == json!({}) || *answer == json!({"deliveries": []}), "{call}: {answer}");
    } else if path == WEFT_LINES_ROUTE.1 {
        assert_eq!(*answer, json!({"lines_from": "warn"}), "{call}: its server is not switched on");
    } else if let Some(kept) = answer.get("kept") {
        let size = if call == LINES_OF_BUILDS { 2 * size } else { size };
        assert!(*kept == json!(size) || *kept == json!(true), "{call}: {answer}");
    }
}

/// What srv_octocat_0's agent sends to `path`, where it sends anything: a claim held for a second with the routing table
/// `etag` names, or a report of the team's apps, each by its production. The lines of builds are sent after all the others,
/// so that each project is named in two places.
async fn body(state: &AppState<Postgres>, call: &str, path: &str, etag: &str) -> Option<Value> {
    let team = TeamId::parse("team_octocat").unwrap();
    let mut apps = Vec::new();
    for project in state.projects().list(&team).await.unwrap() {
        let production = state.deployments().list(&project.id).await.unwrap().production.unwrap();
        apps.push((project.id.to_string(), production.to_string()));
    }
    let of_apps = |list: &str, said: Value| {
        let of = |(project, revision): &(String, String)| {
            let mut said = said.clone();
            said["project"] = json!(project);
            said["revision"] = json!(revision);
            said
        };
        Some(json!({"server": SERVER, list: apps.iter().map(of).collect::<Vec<_>>()}))
    };
    match path {
        "/v1/agent/claim" => Some(json!({
            "server": SERVER, "version": VERSION, "memory_mb": 4096, "cpus": 2, "arch": "x86_64",
            "address": "95.217.0.1", "folder": "folder", "updates_itself": true, "runs": true, "builds_ahead": true,
            "takes_folders": true, "takes_memory": true, "spreads": true, "wait_seconds": 1, "routes": etag,
        })),
        "/v1/agent/deliveries/claim" => Some(json!({"server": SERVER, "most": 4, "wait_seconds": 1})),
        "/v1/agent/apps" => of_apps("apps", json!({"state": "running"})),
        "/v1/agent/metrics" => {
            let totals = MinuteTotals { requests: 1, ok: 1, ..MinuteTotals::default() };
            of_apps("minutes", json!({"minute": teams::NOW - teams::NOW % MINUTE_MS, "totals": totals}))
        }
        "/v1/agent/builds/gone" => of_apps("builds", json!({})),
        "/v1/agent/disk" => of_apps("apps", json!({"writes": {"files": 1, "bytes": 1}})),
        "/v1/agent/logs" => {
            let of =
                |process| of_apps("lines", json!({"process": process, "at": teams::NOW, "text": "ready"}));
            let (mut sent, builds) = (of("web")?, of("build")?);
            if call == LINES_OF_BUILDS {
                sent["lines"].as_array_mut()?.extend(builds["lines"].as_array()?.iter().cloned());
            }
            Some(sent)
        }
        "/v1/agent/hygiene" => {
            let hygiene =
                json!({"reboot_required": false, "unattended_upgrades": "enabled", "agent_version": VERSION});
            Some(json!({"server": SERVER, "hygiene": hygiene}))
        }
        "/v1/agent/weft-lines" => {
            let line =
                json!({"at": teams::NOW, "level": "warn", "module": "weft_agent", "message": "a warning"});
            Some(json!({"server": SERVER, "program": "agent", "release": VERSION, "lines": [line]}))
        }
        _ => None,
    }
}
