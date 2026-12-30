//! What each call a server repeats costs the database, held to its numbers as the dashboard's calls are. Every server
//! makes these every few seconds or minutes, asked for or not, so what they cost is what a control plane's few
//! connections are busy with while nobody does anything. A connection is busy for each statement (a `BEGIN` and a
//! `COMMIT` too) and for each ping it is given back with (decision 0244), so both are counted.

#[path = "database_trips_agents_disk_tests.rs"]
mod disk;
#[path = "database_trips_agents_rows_tests.rs"]
mod rows;
#[path = "database_trips_agents_services_tests.rs"]
mod services;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::http::{Method as Verb, header};
use serde_json::{Value, json};
use weft_adapter_fakes::{FakeStripe, MemoryDns, PLAN_PRICE};
use weft_adapter_postgres::Shares;
use weft_contracts::weft_lines::WEFT_LINES_ROUTE;
use weft_contracts::{AGENT_ROUTES, Method, VERSION};
use weft_domain::{
    MinuteTotals, PlanStanding, RevisionId, RevisionStatus, Rollout, ServerId, Stage, TeamBilling, TeamId,
};
use weft_ports::{MINUTE_MS, RolloutStore, ServerStore};

use self::rows::{PARTS, part_to_change, whole};
use super::super::billing::tests::SECRET;
use super::super::session_tests::send;
use super::relay::{Counted, Relay, Trip, new_database, run};
use super::writes::WRITES;
use super::{teams, verdict_in};
use crate::http::router;
use crate::names::publish_once;
use crate::state::{AppState, Postgres};

pub(super) type Route = (Method, &'static str);

/// The statements a call makes, and the pings.
type Cost = (usize, usize);

/// A call by what it is, its route, the row whose statements it makes too, if any, and what it costs beside that one: a
/// small team and a large one.
type Call = (&'static str, Route, Option<&'static str>, Cost, Cost);

/// The server that calls: `teams::PROJECT`'s production is on it.
pub(super) const SERVER: &str = "srv_octocat_0";

pub(super) const CLAIM: Route = (Method::Post, "/v1/agent/claim");
const DELIVERIES: Route = (Method::Post, "/v1/agent/deliveries/claim");

/// The claim an idle server has held, but for the hours in which a release goes out to the servers.
const HELD: &str = "a held claim";
/// The claim held while the agent's release goes out in stages, as in every row of a claim but `HELD`'s.
const WHILE_ONE_GOES_OUT: &str = "the same while a release goes out";
/// The claim that is held while a build of the team waits that its server cannot take.
const WHILE_ONE_WAITS: &str = "a claim held while a build waits";
/// The same where the control plane bills, and the team's plan is on.
const WHILE_ONE_WAITS_BILLED: &str = "the same with a plan on";
const DELIVERIES_HELD: &str = "a held deliveries claim";
/// Log lines of each app and of its build, which are kept a second time with their deployment.
const LINES_OF_BUILDS: &str = "log lines, of builds too";
/// How many builds wait during each of the two: as many cost what one does.
const WAITING: [usize; 2] = [1, 20];

/// Each call a server repeats, with what it costs for a team of 1 server and 1 project, and of 50 and 50. A report names
/// every app of the team, and is kept in as many statements for fifty as for one.
///
/// Written so that two changes to what different calls cost merge by themselves, with the right numbers: a call that
/// makes all that another does names that row, which stands above it, and holds only what it costs beside it; no sum is
/// kept; and the line above each row keeps two changes to neighbours apart for git.
const AGENT_CALLS: &[Call] = &[
    // Read only when a claim says that it changed (decision 0043): a claim that is held costs none of it.
    ("the routing table", (Method::Get, "/v1/agent/routes"), None, (2, 1), (2, 1)),
    // Its look, its key's check, the switch for log lines, the heartbeat and the agent's release: what is asked before it
    // is held on one connection, and the rest on another.
    (HELD, CLAIM, None, (5, 2), (5, 2)),
    // The fleet the release goes to.
    (WHILE_ONE_GOES_OUT, CLAIM, Some(HELD), (1, 0), (1, 0)),
    // Two reads say that the build is not its server's to take.
    (WHILE_ONE_WAITS, CLAIM, Some(WHILE_ONE_GOES_OUT), (2, 0), (2, 0)),
    // What the team's plan is.
    (WHILE_ONE_WAITS_BILLED, CLAIM, Some(WHILE_ONE_WAITS), (1, 0), (1, 0)),
    // Asked for background jobs beside the claim for work.
    (DELIVERIES_HELD, DELIVERIES, None, (2, 1), (2, 1)),
    // What became of each app's production.
    ("the apps' states", weft_contracts::APPS_ROUTE, None, (10, 3), (10, 3)),
    // A minute of each app's requests.
    ("metrics", (Method::Post, "/v1/agent/metrics"), None, (7, 2), (7, 2)),
    // What each app wrote to its server's disk.
    ("disk", (Method::Post, "/v1/agent/disk"), None, (7, 2), (7, 2)),
    // What each app said.
    ("log lines", (Method::Post, "/v1/agent/logs"), None, (6, 2), (6, 2)),
    // What each app's build said too, which is kept with its deployment as well.
    (LINES_OF_BUILDS, (Method::Post, "/v1/agent/logs"), None, (9, 2), (9, 2)),
    // Whether the server is due a restart, and updates itself.
    ("hygiene", weft_contracts::HYGIENE_ROUTE, None, (6, 2), (6, 2)),
    // Asked of the builds a server has on its disk.
    ("which builds are gone", weft_contracts::gone_builds::GONE_BUILDS_ROUTE, None, (3, 1), (3, 1)),
    // Where the team's builds are kept.
    ("the team's bucket", (Method::Get, "/v1/agent/storage"), None, (2, 1), (2, 1)),
    // Asked where the routing table says that it changed: the deleted ones, the team's and their links.
    ("the services it is to run", (Method::Get, services::PATH), None, (4, 1), (4, 1)),
    // All of them again each minute, with nothing new. A word that changes one is written in a step of its own.
    ("how its services stand", (Method::Post, services::PATH), None, (3, 1), (3, 1)),
    // Sent only while the server is switched on.
    ("Weft's own lines", WEFT_LINES_ROUTE, None, (2, 1), (2, 1)),
];

/// An idle server's turn, which each count prints the cost of: two claims, held until they run out. A hundred servers make
/// five turns a second, so with the database 70 ms a trip away, each three trips of a turn keep one more of a control
/// plane's ten connections busy.
const TURN: [&str; 2] = [HELD, DELIVERIES_HELD];

/// The routes that no server calls by its own clock, and why: they need no number, and take no place in agents' share of
/// the connections (`claim_places.rs`), as a person mostly waits for them.
pub(super) const NOT_REPEATED: [(Route, &str); 8] = [
    (
        (Method::Post, "/v1/agent/jobs/{id}/renew"),
        "made only while a build is under way, whose lease it keeps",
    ),
    ((Method::Post, "/v1/agent/jobs/{id}/report"), "made once a build, which goes live by it"),
    ((Method::Post, "/v1/agent/deliveries/{id}/report"), "made once each time a background job is delivered"),
    ((Method::Post, "/v1/agent/smoke-tests"), "made once a preview, as it goes live"),
    (weft_contracts::seals::SEAL_ROUTE, "made once an object kept in the team's bucket"),
    (weft_contracts::uploads::FETCH_ROUTE, "made once a build of a folder"),
    (weft_contracts::challenges::KEEP_ROUTE, "made once a challenge of a certificate's order"),
    (weft_contracts::challenges::TAKE_BACK_ROUTE, "made once a challenge of a certificate's order"),
];

#[tokio::test]
async fn each_call_a_server_repeats_makes_its_numbers_for_a_team_of_one() {
    hold(1, Duration::ZERO, |(.., one, _)| one).await;
}

/// What a call costs is its own, however late its connections are back: the pool opens another where none is.
#[tokio::test]
async fn a_database_that_answers_pings_late_changes_no_number() {
    hold(1, Duration::from_millis(10), |(.., one, _)| one).await;
}

#[tokio::test]
async fn each_call_a_server_repeats_makes_its_numbers_for_a_team_of_fifty() {
    hold(50, Duration::ZERO, |(.., fifty)| fifty).await;
}

/// Those of `routes` with neither a number nor a reason to need none.
fn unnumbered(routes: &[Route]) -> Vec<String> {
    let numbered = |route: &Route| {
        AGENT_CALLS.iter().any(|(_, of, ..)| of == route) || WRITES.iter().any(|(_, of, ..)| of == route)
    };
    let excused = |route: &Route| NOT_REPEATED.iter().any(|(of, _)| of == route);
    let without = routes.iter().filter(|route| !numbered(route) && !excused(route));
    without.map(|(method, path)| format!("{} {path}", method.as_str())).collect()
}

#[test]
fn every_route_of_an_agent_has_its_numbers_or_a_reason_to_need_none() {
    let without = unnumbered(AGENT_ROUTES);
    assert!(
        without.is_empty(),
        "give each a row in AGENT_CALLS or WRITES, or a reason in NOT_REPEATED: {without:?}"
    );
    let gone: Vec<_> = NOT_REPEATED.iter().filter(|(route, _)| !AGENT_ROUTES.contains(route)).collect();
    assert!(gone.is_empty(), "no agent calls these: take them out of NOT_REPEATED: {gone:?}");
}

#[test]
fn a_route_with_neither_is_named() {
    let made_up = (Method::Post, "/v1/agent/weather");
    assert_eq!(unnumbered(&[AGENT_ROUTES, &[made_up]].concat()), ["POST /v1/agent/weather"]);
}

/// Two teams of `size`, whose names are published, and as many services on `SERVER`.
async fn has_all(database: &str, size: usize) -> AppState<Postgres> {
    let state = teams::plane(database).await;
    teams::two_teams(&state, size).await;
    publish_once(&state, &MemoryDns::default(), false).await.unwrap();
    services::with_services(database, &state, size).await;
    state
}

/// Counts every call for a team of `size`, whose database answers each ping `late`, and says all that is wrong at once.
async fn hold(size: usize, late: Duration, numbers: fn(Call) -> Cost) {
    let database = new_database(&format!("agents_{size}")).await;
    let state = has_all(&database, size).await;
    let nothing_waits = "DELETE FROM jobs; DELETE FROM background_jobs";
    run(&database, nothing_waits).await;
    let (mut wrong, mut off) = (String::new(), BTreeSet::new());
    println!("a server of a team of {size}: statements and pings");
    let turn = TURN.map(|call| whole(call, numbers));
    println!(
        "{:>32} {:>3}",
        "an idle turn, the two together",
        turn.iter().map(|of| of.0 + of.1).sum::<usize>()
    );
    let plan = TeamBilling {
        standing: PlanStanding::Active,
        ..TeamBilling::new(TeamId::parse("team_octocat").unwrap())
    };
    weft_testkit::billing_store::save(&*state.billing, &plan).await;
    for &row in AGENT_CALLS {
        let (call, route, on, ..) = row;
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
            for (what, of) in PARTS {
                let (count, number) = (of((made.trips.len(), made.pings)), of(whole(call, numbers)));
                let Some(said) = verdict_in("AGENT_CALLS", &name, (what, count, number), &made) else {
                    continue;
                };
                off.insert((call, what));
                wrong += &said;
                if let Some(on) = on {
                    let beside = of(whole(on, numbers));
                    wrong += &part_to_change(on, beside, of(numbers(row)), off.contains(&(on, what)));
                }
            }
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
    // ast-grep-ignore: test-limit-counts-a-halt (a real time: how long it is held)
    let a_second = began.elapsed() >= Duration::from_secs(1);
    assert!(!held || a_second, "{call} was not held");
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
    } else if let Some(told) = answer["services"].as_array() {
        let opened = told.iter().filter(|one| one["variables"]["POSTGRES_PASSWORD"] == "pw");
        assert_eq!(opened.count(), size, "{call}");
    } else if let Some(kept) = answer.get("kept") {
        let size = if call == LINES_OF_BUILDS { 2 * size } else { size };
        assert!(*kept == json!(size) || *kept == json!(true), "{call}: {answer}");
    }
}

/// What srv_octocat_0's agent sends to `path`, where it sends anything: a claim held for a second with the routing table
/// `etag` names, or a report of the team's apps, each by its production. The lines of builds are sent after all the others,
/// so that each project is named in two places.
pub(super) async fn body(state: &AppState<Postgres>, call: &str, path: &str, etag: &str) -> Option<Value> {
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
        // It names a project that is not stopped, which costs nothing.
        "/v1/agent/apps" => {
            let mut said = of_apps("apps", json!({"state": "running"}))?;
            said["stopped"] = json!([{"project": apps.first()?.0, "number": 1}]);
            Some(said)
        }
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
        services::PATH => Some(services::said(state).await),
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
