use std::sync::Arc;

use serde_json::{Value, json};
use weft_domain::{ConfigKind, Cron, CronTask, DeploySpec};
use weft_testkit::TempDir;

use super::*;
use crate::claimed::tests::{agent_of, answering};

/// A route of `project`'s production to `revision`, with what `more` adds or changes.
fn route(project: &str, revision: &str, more: &Value) -> Value {
    let mut route = json!({"host": format!("{project}.weft.test"), "project": project, "revision": revision,
        "environment": "production"});
    let changes = more.as_object().unwrap().clone();
    route.as_object_mut().unwrap().extend(changes);
    route
}

fn table(routes: &[Value]) -> RoutingTable {
    serde_json::from_value(json!({ "routes": routes })).unwrap()
}

/// What each route names, once this server, with the builds of `built`, was served `before` and is asked for `asked`.
fn served(before: &[Value], asked: &[Value], working: bool, built: &[&str]) -> Vec<String> {
    let has = |route: &HostRoute| built.contains(&route.revision.as_str());
    let (served, _) = servable(table(asked), &table(before), working, has);
    served.routes.into_iter().map(|route| route.revision).collect()
}

#[test]
fn keeps_a_routes_revision_until_the_build_of_the_next_is_here() {
    let (was, now) = ([route("prj_1", "rev_1", &json!({}))], [route("prj_1", "rev_0", &json!({}))]);
    for working in [true, false] {
        assert_eq!(served(&was, &now, working, &["rev_1"]), ["rev_1"]);
        assert_eq!(served(&was, &now, working, &["rev_0", "rev_1"]), ["rev_0"]);
        // With neither here there is nothing to keep serving, and what is routed is said, to be built.
        assert_eq!(served(&was, &now, working, &[]), ["rev_0"]);
        assert_eq!(served(&[], &now, working, &["rev_1"]), ["rev_0"]);
    }
}

#[test]
fn keeps_a_preview_by_its_name_and_production_under_any() {
    let preview = |host: &str, revision: &str| {
        route("prj_1", revision, &json!({"host": host, "environment": "preview"}))
    };
    let was = [route("prj_1", "rev_1", &json!({})), preview("a.weft.test", "rev_a")];
    let built = ["rev_1", "rev_a"];
    let now = [preview("a.weft.test", "rev_a2"), preview("b.weft.test", "rev_b")];
    assert_eq!(served(&was, &now, true, &built), ["rev_a", "rev_b"], "another branch's is not its");
    let domain = [route("prj_1", "rev_0", &json!({"host": "shop.example"}))];
    assert_eq!(served(&was, &domain, true, &built), ["rev_1"], "a domain added meanwhile");
    let other = [route("prj_2", "rev_0", &json!({}))];
    assert_eq!(served(&was, &other, true, &built), ["rev_0"], "never another project's");
}

#[test]
fn keeps_nothing_that_is_no_longer_routed_and_all_else_is_as_the_control_plane_says() {
    let was = table(&[route("prj_1", "rev_1", &json!({})), route("prj_2", "rev_2", &json!({}))]);
    let mut now = table(&[route("prj_1", "rev_0", &json!({"freeze_after_seconds": 60}))]);
    now.key = Some("ed25519:new".to_owned());
    let (served, _) = servable(now.clone(), &was, true, |route| route.revision != "rev_0");
    now.routes[0].revision = "rev_1".to_owned();
    assert_eq!(served, now);
}

#[test]
fn leaves_an_app_that_is_arriving_or_leaving_to_its_move() {
    let was = [route("prj_1", "rev_1", &json!({}))];
    let to = |part: Value| [route("prj_1", "rev_0", &json!({ "moving": part }))];
    for part in ["arriving", "leaving"] {
        let now = to(json!({"part": part, "id": "mov_1"}));
        assert_eq!(served(&was, &now, true, &["rev_1"]), ["rev_0"], "{part}");
    }
    let arrived = to(json!({"part": "arrived", "id": "mov_1"}));
    assert_eq!(served(&was, &arrived, true, &["rev_1"]), ["rev_1"], "placed here, and served here");
}

/// Decision 0178: another of the app's servers takes the visitors of a revision this one has no build of. What it
/// cannot take (what an edge server passed here) waits for a job that comes next, not for one that has the server.
#[test]
fn sends_a_spreads_visitors_on_unless_a_job_holds_its_build_up() {
    let was = [route("prj_1", "rev_1", &json!({}))];
    let runs =
        |revision: &str| json!({"servers": [{"id": "srv_2", "address": "203.0.113.2", "runs": [revision]}]});
    let now = [route("prj_1", "rev_2", &runs("rev_2"))];
    assert_eq!(served(&was, &now, false, &["rev_1"]), ["rev_2"]);
    assert_eq!(served(&was, &now, true, &["rev_1"]), ["rev_1"]);
    let nowhere = [route("prj_1", "rev_2", &runs("rev_1"))];
    assert_eq!(served(&was, &nowhere, false, &["rev_1"]), ["rev_1"], "it runs nowhere yet");
}

/// An agent serving prj_1's `rev_1`, whose cron is due every minute, whose control plane now routes `rev_0`.
fn rolled_back(data: &TempDir) -> (Agent, RoutingTable) {
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    spec.crons.push(Cron { task: CronTask::Path("/tick".to_owned()), schedule: "* * * * *".to_owned() });
    build(data, "rev_1", &spec);
    let was = json!({"routes": [route("prj_1", "rev_1", &json!({}))]}).to_string();
    std::fs::write(data.path().join("routes.json"), was).unwrap();
    let asked = json!({"routes": [route("prj_1", "rev_0", &json!({}))]});
    let body = asked.to_string();
    let url = answering(move |_, _| (200, body.clone()));
    let agent = agent_of(data, &url, weft_adapter_fakes::ScriptedRunner::default(), Arc::default());
    (agent, serde_json::from_value(asked).unwrap())
}

fn build(data: &TempDir, revision: &str, spec: &DeploySpec) {
    let builds = data.path().join("builds/prj_1");
    std::fs::create_dir_all(&builds).unwrap();
    std::fs::write(builds.join(format!("{revision}.deploy.json")), serde_json::to_vec(spec).unwrap())
        .unwrap();
}

#[test]
fn a_build_whose_job_still_runs_is_not_here_yet_and_the_log_says_once_what_is_served() {
    let data = TempDir::new("agent-unbuilt");
    let (agent, asked) = rolled_back(&data);
    let served = |working: bool| agent.take_routes(&asked, working).routes[0].revision.clone();
    assert_eq!([served(true), served(true)], ["rev_1", "rev_1"]);
    assert_eq!(
        agent.asked_routes(),
        Some(asked.clone()),
        "what is built next and how far a move is go by it"
    );
    agent.apps.building("prj_1/rev_0".to_owned());
    build(&data, "rev_0", &DeploySpec::empty(ConfigKind::Procfile));
    assert_eq!(served(true), "rev_1", "its processes may not be up before its job has ended");
    assert_eq!(served(false), "rev_0");
    let notes = agent.apps.notes();
    let said: Vec<String> = notes.lock().unwrap().iter().map(|line| line.text.clone()).collect();
    assert_eq!(said, ["this server has no build of rev_0: it serves rev_1 until it has built it"]);
}

/// The job that builds `rev_0` here again, or `ahead` of a server that will want it.
fn rebuild(ahead: bool) -> AssignedJob {
    let work = json!({"kind": "build", "project": "prj_1", "revision": "rev_0", "repo": "acme/shop", "branch": "main",
        "production": true, "again": true, "ahead": ahead});
    serde_json::from_value(json!({"id": "job_1", "lease_seconds": 60, "work": work})).unwrap()
}

/// What `agent` says prj_1's `revision` stands in for, and why that one's build failed.
fn said(agent: &Agent, revision: &str) -> Option<(String, Option<String>)> {
    let app = json!({"project": "prj_1", "revision": revision, "state": "running"});
    let mut apps = vec![serde_json::from_value::<ReportedApp>(app).unwrap()];
    agent.unbuilt.say(&mut apps);
    apps.remove(0).stands_in_for.map(|other| (other.revision.to_string(), other.failed.map(String::from)))
}

#[test]
fn says_what_production_is_served_by_meanwhile_and_why_the_build_failed_until_it_is_here() {
    let data = TempDir::new("agent-unbuilt-word");
    let (agent, asked) = rolled_back(&data);
    let waits = |why: Option<&str>| Some(("rev_0".to_owned(), why.map(str::to_owned)));
    agent.take_routes(&asked, false);
    assert_eq!((said(&agent, "rev_1"), said(&agent, "rev_0")), (waits(None), None));
    agent.unbuilt.ended(&rebuild(true), &Err("a prebuild for another server".to_owned()), agent.apps.now());
    assert_eq!(said(&agent, "rev_1"), waits(None));
    agent.unbuilt.ended(
        &rebuild(false),
        &Err("`npm ci` exited with 1:\nmany lines\nno such package".to_owned()),
        agent.apps.now(),
    );
    agent.take_routes(&asked, true);
    assert_eq!(
        said(&agent, "rev_1"),
        waits(Some("`npm ci` exited with 1: no such package")),
        "tried again, still so"
    );

    let mut preview = asked.clone();
    preview.routes[0].environment = RouteEnvironment::Preview;
    agent.take_routes(&preview, false);
    assert_eq!(said(&agent, "rev_1"), None, "of production alone");
    agent.take_routes(&asked, false);
    build(&data, "rev_0", &DeploySpec::empty(ConfigKind::Procfile));
    agent.take_routes(&asked, false);
    assert_eq!(said(&agent, "rev_1"), None, "its build is here");
    assert!(agent.unbuilt.failed.lock().unwrap().is_empty(), "nothing waits for it");
}

#[test]
fn a_build_that_failed_is_still_said_to_have_when_production_is_pointed_back_at_it() {
    let data = TempDir::new("agent-unbuilt-again");
    let (agent, asked) = rolled_back(&data);
    let mut elsewhere = asked.clone();
    elsewhere.routes[0].revision = "rev_1".into();
    agent.take_routes(&asked, false);
    agent.unbuilt.ended(&rebuild(false), &Err("no such package".to_owned()), agent.apps.now());
    agent.take_routes(&elsewhere, false);
    assert_eq!(said(&agent, "rev_1"), None, "production serves what it points at");
    agent.take_routes(&asked, false);
    assert_eq!(
        said(&agent, "rev_1"),
        Some(("rev_0".to_owned(), Some("no such package".to_owned()))),
        "it is not built again before the next round, so why it is not here is still so"
    );
    let next_round = Timestamp::from_millis(agent.apps.now().as_millis() + 600_000);
    agent.unbuilt.forget(&BTreeSet::new(), next_round, data.path());
    assert_eq!(said(&agent, "rev_1"), Some(("rev_0".to_owned(), None)), "by then it is built anew");
}

#[test]
fn the_crons_of_what_is_served_go_on() {
    let data = TempDir::new("agent-unbuilt-crons");
    let (agent, _) = rolled_back(&data);
    agent.run_crons().into_iter().for_each(|call| call.join().unwrap());
    let notes = agent.apps.notes();
    let called: Vec<String> = notes.lock().unwrap().iter().map(|line| line.revision.clone()).collect();
    assert_eq!(called, ["rev_1"], "production's crons stopped with the rollback");
}
