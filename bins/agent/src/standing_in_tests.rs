use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;

use serde_json::{Value, json};
use weft_adapter_fakes::{FixtureSource, MemoryRuntime, ScriptedRunner};
use weft_contracts::{AppsReport, AssignedJob, HostRoute, RouteEnvironment, RoutingTable};
use weft_ports::{ProcessStatus, Runtime};
use weft_testkit::TempDir;

use super::*;
use crate::Turn;
use crate::client::Client;
use crate::unbuilt::servable;
use crate::work::Worked;

fn table(json: &Value) -> RoutingTable {
    serde_json::from_value(json.clone()).unwrap()
}

/// shop's production at `host` with `revision`, and what else its route says.
fn production(host: &str, revision: &str, more: &Value) -> Value {
    let mut route =
        json!({"host": host, "project": "prj_1", "revision": revision, "environment": "production"});
    route.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    route
}

/// What `now` names once `last` was served, with `here` the revisions built here: each route's host and revision, and
/// which production waits for, with what serves meanwhile.
fn stood_in(last: &Value, now: &Value, here: &[&str]) -> (RoutingTable, Vec<(String, String)>) {
    let built = |route: &HostRoute| here.contains(&route.revision.as_str());
    let (held, standing_in) = servable(table(now), &table(last), false, built, built);
    let waits = StandingIn::default();
    waits.follow(standing_in);
    let waits = waits.now().waits.iter().map(|wait| (wait.routed.clone(), wait.serves.clone())).collect();
    (held, waits)
}

fn named(table: &RoutingTable) -> Vec<(&str, &str)> {
    table.every_route().map(|route| (route.host.as_str(), route.revision.as_str())).collect()
}

fn waits_for(wanted: &str, serves: &str) -> Vec<(String, String)> {
    vec![(wanted.to_owned(), serves.to_owned())]
}

#[test]
fn production_keeps_the_revision_it_served_until_the_one_it_names_is_built_here() {
    let last = json!({"routes": [production("shop.test", "rev_1", &json!({}))]});
    let now = json!({
        "routes": [
            production("shop.test", "rev_2", &json!({})),
            production("www.shop.test", "rev_2", &json!({})),
            {"host": "a--shop.test", "project": "prj_1", "revision": "rev_3", "environment": "preview"}
        ],
        "firewalls": [{"project": "prj_1", "cloudflare": ["www.shop.test"]}]
    });
    let (held, waits) = stood_in(&last, &now, &["rev_1"]);
    let as_named = [("shop.test", "rev_1"), ("www.shop.test", "rev_1"), ("a--shop.test", "rev_3")];
    assert_eq!(named(&held), as_named, "its new domain too, and a preview is no production");
    assert_eq!(held.firewalls, table(&now).firewalls, "by the rules it has now");
    assert_eq!(waits, waits_for("rev_2", "rev_1"));

    let (moved, waits) = stood_in(&last, &now, &["rev_1", "rev_2"]);
    assert_eq!((moved, waits), (table(&now), Vec::new()), "built: served at once");
    let (unserved, waits) = stood_in(&last, &now, &[]);
    assert_eq!((unserved, waits), (table(&now), Vec::new()), "nothing here can stand in");
    let (other, waits) = stood_in(&json!({"routes": []}), &now, &["rev_1"]);
    assert_eq!((other, waits), (table(&now), Vec::new()), "a build never served with is not production's");
}

#[test]
fn a_production_made_private_or_taken_away_is_so_while_another_stands_in() {
    let last = json!({"routes": [production("shop.test", "rev_1", &json!({}))]});
    let private = json!({"routes": [], "private": [production("shop.test", "rev_2", &json!({}))]});
    let (held, waits) = stood_in(&last, &private, &["rev_1"]);
    assert!(held.routes.is_empty(), "no visitor is answered");
    assert_eq!((named(&held), waits), (vec![("shop.test", "rev_1")], waits_for("rev_2", "rev_1")));
    let (gone, waits) = stood_in(&last, &json!({"routes": []}), &["rev_1"]);
    assert_eq!((gone, waits), (RoutingTable::default(), Vec::new()), "taken down, or deleted: gone at once");
}

#[test]
fn what_a_move_or_another_server_serves_is_left_to_it() {
    let last = json!({"routes": [production("shop.test", "rev_1", &json!({}))]});
    let with = |more: &Value| {
        let now = json!({"routes": [production("shop.test", "rev_2", more)]});
        let (held, waits) = stood_in(&last, &now, &["rev_1"]);
        (held.routes[0].revision.clone(), waits)
    };
    let as_told = ("rev_2".to_owned(), Vec::new());
    let part = |part: &str| json!({"moving": {"part": part, "id": "mov_1", "to": "203.0.113.2"}});
    assert_eq!(with(&part("forwarding")), as_told, "it runs elsewhere");
    assert_eq!(with(&part("arriving")), as_told, "it is not served here yet");
    assert_eq!(with(&part("arrived")), ("rev_1".to_owned(), waits_for("rev_2", "rev_1")));
    // What still runs here is let go of and stopped, and nothing is built where it is leaving.
    assert_eq!(with(&part("leaving")), ("rev_1".to_owned(), Vec::new()));

    let spread = |runs: &[&str]| json!({"spread_from": "srv_h", "servers": [{"id": "srv_h", "address": "203.0.113.2", "runs": runs}]});
    assert_eq!(with(&spread(&["rev_2"])), as_told, "its home runs the new one: visitors are sent on");
    assert_eq!(with(&spread(&["rev_1"])), ("rev_1".to_owned(), waits_for("rev_2", "rev_1")));
    let home = json!({"servers": [{"id": "srv_s", "address": "203.0.113.2", "runs": ["rev_2"]}]});
    assert_eq!(with(&home).0, "rev_1", "the home goes on running its crons, workers and jobs");
}

#[test]
fn what_stands_in_calls_the_teams_apps_as_production_does() {
    let last = json!({"routes": [production("shop.test", "rev_1", &json!({}))]});
    let app = |revision: &str, environment: &str, more: &Value| {
        let mut app =
            json!({"project": "prj_1", "name": "shop", "revision": revision, "environment": environment});
        app.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        app
    };
    let now = json!({
        "routes": [production("shop.test", "rev_2", &json!({}))],
        "calls": {
            "projects": [], "networks": [],
            "apps": [
                app("rev_1", "preview", &json!({"branch": "main"})),
                app("rev_2", "production", &json!({"host": "shop.test"}))
            ]
        }
    });
    let (held, _) = stood_in(&last, &now, &["rev_1"]);
    let calls = held.calls.unwrap();
    let caller = calls.apps.iter().find(|app| app.revision == "rev_1").unwrap();
    assert_eq!(caller.environment, RouteEnvironment::Production);
    let called: Vec<&str> = calls.apps.iter().filter_map(|app| app.host.as_deref()).collect();
    assert_eq!(called, ["shop.test"], "it is called once, where production is");
}

#[test]
fn while_a_job_is_worked_on_the_rules_of_what_is_served_are_the_newest() {
    let blog = |revision: &str| json!({"host": "blog.test", "project": "prj_2", "revision": revision, "environment": "production"});
    let last = json!({"routes": [
        production("shop.test", "rev_1", &json!({})), blog("rev_7"),
        {"host": "docs.test", "project": "prj_3", "revision": "rev_5", "environment": "production"}
    ]});
    let now = table(&json!({
        "routes": [production("www.shop.test", "rev_2", &json!({"moving": {"part": "leaving", "id": "mov_1"}}))],
        "private": [blog("rev_8")],
        "access": [{"project": "prj_1", "allowed": ["user:octocat"], "protect_production": true}]
    }));
    let built = |route: &HostRoute| ["rev_1", "rev_5", "rev_7"].contains(&route.revision.as_str());
    let (held, _) = servable(now.clone(), &table(&last), true, built, built);
    assert_eq!(held.access, now.access);
    let hosts = |routes: &[HostRoute]| -> Vec<(String, String)> {
        routes.iter().map(|r| (r.host.clone(), r.revision.clone())).collect()
    };
    let pair = |host: &str, revision: &str| (host.to_owned(), revision.to_owned());
    assert_eq!(hosts(&held.routes), [pair("www.shop.test", "rev_1")], "docs is gone");
    assert_eq!(hosts(&held.private), [pair("blog.test", "rev_7")], "private at once, on the build that runs");
    assert_eq!(held.routes[0].moving, now.routes[0].moving, "and a move goes on");
}

/// A control plane that answers `/v1/agent/routes` with its table and keeps what it is told the server serves.
#[derive(Clone, Default)]
struct ControlPlane {
    table: Arc<Mutex<Value>>,
    told: Arc<Mutex<Vec<AppsReport>>>,
}

impl ControlPlane {
    fn listen(&self) -> String {
        let listener = TcpListener::bind(("127.0.0.1", weft_testkit::free_port())).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let this = self.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().filter_map(Result::ok) {
                let mut reader = BufReader::new(&stream);
                let (mut asked, mut length) = (String::new(), 0);
                reader.read_line(&mut asked).unwrap();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line.trim_end().is_empty() {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                if asked.contains("/v1/agent/apps") {
                    this.told.lock().unwrap().push(serde_json::from_slice(&body).unwrap());
                }
                let answer = if asked.contains("/v1/agent/routes") {
                    this.table.lock().unwrap().to_string()
                } else {
                    "{}".to_owned()
                };
                let _ = write!(
                    &stream,
                    "HTTP/1.1 200 X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                    answer.len()
                );
            }
        });
        url
    }

    fn names(&self, revision: &str) {
        *self.table.lock().unwrap() = json!({"routes": [production("shop.weft.test", revision, &json!({}))]});
    }

    /// What it was last told stands in for what, and why that one's build failed.
    fn last_told(&self) -> Vec<(String, Option<ReportedStandIn>)> {
        let told = self.told.lock().unwrap();
        let said = |app: &ReportedApp| (app.revision.to_string(), app.stands_in_for.clone());
        told.last().map_or_else(Vec::new, |report| report.apps.iter().map(said).collect())
    }
}

/// shop on this server, its production running rev_1's worker, and its control plane.
fn shop(data: &TempDir, runtime: &Arc<MemoryRuntime>) -> (Agent, ControlPlane) {
    let mut agent = crate::tests::stranded(data, Arc::clone(runtime));
    let control_plane = ControlPlane::default();
    control_plane.names("rev_1");
    agent.client = Client::new(&control_plane.listen(), "t", "srv_1", (None, None), None, data.path());
    agent.runner = Arc::new(ScriptedRunner::default());
    agent.sync().unwrap();
    (agent, control_plane)
}

fn stands_in_for_rev_2(failed: Option<SaidReason>) -> Option<ReportedStandIn> {
    Some(ReportedStandIn { revision: "rev_2".into(), failed })
}

fn job() -> AssignedJob {
    let work = json!({
        "kind": "build", "project": "prj_1", "revision": "rev_2", "repo": "acme/shop", "branch": "feature/login",
        "again": true, "production": false
    });
    AssignedJob { id: "job_1".to_owned(), work: serde_json::from_value(work).unwrap(), lease_seconds: 60 }
}

/// Does the job, and does not yet report it.
fn work(agent: &Agent) -> Result<(), String> {
    agent.work(&job(), &mut Worked::default())
}

/// Does the job and reports it.
fn rebuild(agent: &Agent) -> Result<(), String> {
    let Turn::Worked(done) = agent.do_claimed(&job()).unwrap() else { panic!("it did no job") };
    done.outcome
}

fn served(agent: &Agent) -> String {
    agent.last_routes().unwrap().routes[0].revision.clone()
}

fn workers(runtime: &MemoryRuntime) -> Vec<String> {
    let running =
        runtime.processes().unwrap().into_iter().filter(|(_, status)| *status == ProcessStatus::Running);
    running.map(|(id, _)| id).collect()
}

#[test]
fn production_moves_over_once_the_build_it_waits_for_is_ready_and_one_revisions_worker_runs_throughout() {
    let data = TempDir::new("agent-standing-in");
    let runtime = Arc::new(MemoryRuntime::default());
    let (mut agent, control_plane) = shop(&data, &runtime);
    control_plane.names("rev_2");
    agent.sync().unwrap();
    assert_eq!(served(&agent), "rev_1", "what the router reads names what runs here");
    assert_eq!(workers(&runtime), ["prj_1.rev_1.worker"]);
    let lacks = |agent: &Agent| -> Vec<String> {
        agent.missing(&agent.last_routes().unwrap()).into_iter().map(|build| build.revision.into()).collect()
    };
    assert_eq!(lacks(&agent), ["rev_2"], "and it asks for the one it lacks");
    assert_eq!(control_plane.last_told(), [("rev_1".to_owned(), stands_in_for_rev_2(None))]);

    // The first build fails: it says why, goes on serving, and asks again.
    agent.source = Box::new(FixtureSource::new("acme/other", &[]));
    let why = rebuild(&agent).unwrap_err();
    assert_eq!((served(&agent).as_str(), lacks(&agent)), ("rev_1", vec!["rev_2".to_owned()]));
    let said = stands_in_for_rev_2(Some(StandsInFor::held(why)));
    assert_eq!(control_plane.last_told(), [("rev_1".to_owned(), said)]);
    assert_eq!(workers(&runtime), ["prj_1.rev_1.worker"]);

    // The next is ready. Its worker starts as production moves over, once the other's has stopped.
    agent.source = Box::new(FixtureSource::new("acme/shop", &[("Procfile", "worker: node jobs.js v2\n")]));
    work(&agent).unwrap();
    assert_eq!(
        (served(&agent).as_str(), workers(&runtime)),
        ("rev_1", vec!["prj_1.rev_1.worker".to_owned()])
    );
    agent.sync().unwrap();
    assert_eq!(
        (served(&agent).as_str(), workers(&runtime)),
        ("rev_2", vec!["prj_1.rev_2.worker".to_owned()])
    );
    assert_eq!(control_plane.last_told(), [("rev_2".to_owned(), None)]);
    assert!(lacks(&agent).is_empty());
}

/// The activity log's line is written from the job's end, unless this server's own word had said it by then.
#[test]
fn a_build_that_failed_is_its_jobs_to_tell_before_this_server_says_so_of_what_it_serves() {
    let data = TempDir::new("agent-standing-in-said");
    let (mut agent, control_plane) = shop(&data, &Arc::new(MemoryRuntime::default()));
    control_plane.names("rev_2");
    agent.sync().unwrap();
    agent.source = Box::new(FixtureSource::new("acme/other", &[]));
    let why = work(&agent).unwrap_err();
    // What it serves is said beside a job too, as often as every two seconds.
    agent.ship_states();
    assert_eq!(control_plane.last_told(), [("rev_1".to_owned(), stands_in_for_rev_2(None))]);
    assert_eq!(rebuild(&agent).unwrap_err(), why);
    let said = stands_in_for_rev_2(Some(StandsInFor::held(why)));
    assert_eq!(control_plane.last_told(), [("rev_1".to_owned(), said)]);
}

#[test]
fn a_build_that_does_not_start_is_not_moved_over_to() {
    let data = TempDir::new("agent-standing-in-start");
    let (agent, control_plane) = shop(&data, &Arc::new(MemoryRuntime::default()));
    control_plane.names("rev_2");
    agent.sync().unwrap();
    let end = agent.while_standing_in(("prj_1", "rev_2"), || {
        agent.apps.building("prj_1/rev_2".to_owned());
        std::fs::write(agent.deploy_spec("prj_1", "rev_2"), "{}").unwrap();
        assert!(!agent.built("prj_1", "rev_2", true), "its processes have yet to answer");
        Err("its web process exited 1".to_owned())
    });
    assert!(end.is_err());
    agent.sync().unwrap();
    assert_eq!(served(&agent), "rev_1");
    assert!(!agent.deploy_spec("prj_1", "rev_2").exists(), "it is built again");
}

#[test]
fn the_rules_of_what_stands_in_are_read_while_the_build_goes_on() {
    let data = TempDir::new("agent-standing-in-rules");
    let (agent, control_plane) = shop(&data, &Arc::new(MemoryRuntime::default()));
    control_plane.names("rev_2");
    agent.refresh_routes(true).unwrap();
    assert_eq!(served(&agent), "rev_1");
    let private = json!({"routes": [], "private": [production("shop.weft.test", "rev_2", &json!({}))]});
    *control_plane.table.lock().unwrap() = private;
    agent.refresh_routes(true).unwrap();
    let table = agent.last_routes().unwrap();
    assert!(table.routes.is_empty(), "private at once, not once the build ends");
    assert_eq!(table.private[0].revision, "rev_1");
}

#[test]
fn jobs_reach_what_stands_in_with_the_key_it_was_given() {
    let data = TempDir::new("agent-standing-in-key");
    let (agent, control_plane) = shop(&data, &Arc::new(MemoryRuntime::default()));
    let env = data.path().join("builds/prj_1/rev_1.env.json");
    std::fs::write(env, json!({KEY_VARIABLE: "weft_app_of_rev_1"}).to_string()).unwrap();
    assert_eq!(agent.own_key("prj_1", "rev_1"), None, "production's own, which the delivery carries");
    control_plane.names("rev_2");
    agent.sync().unwrap();
    assert_eq!(agent.own_key("prj_1", "rev_1").as_deref(), Some("weft_app_of_rev_1"));
}
