//! The agent's part in a move (decision 0071), as its reconcile loop, its wake and its reports carry it out on a
//! server with shop's worker built (`stranded`: the last routing table, read from disk).

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Value, json};
use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_contracts::{MoveReached, RouterLoad};
use weft_ports::{ProcessStatus, Runtime};
use weft_testkit::TempDir;

use super::stranded;
use crate::moves::{self, Here};

const NOW: u64 = 1_000_000;
const SHOP: &str = "prj_1/rev_1";

/// Gives shop's route this server's part in a move.
fn part(data: &TempDir, moving: &Value) {
    let routes = json!({"routes": [
        {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production",
         "moving": moving}
    ]});
    std::fs::write(data.path().join("routes.json"), routes.to_string()).unwrap();
}

/// The router beside the agent, saying now which apps it may still send a request to.
fn router_sends_to(data: &TempDir, routed: &[&str]) {
    let load = RouterLoad {
        at: NOW,
        routed: routed.iter().map(|key| (*key).to_owned()).collect::<BTreeSet<_>>(),
        ..RouterLoad::default()
    };
    std::fs::write(data.path().join("load.json"), serde_json::to_vec(&load).unwrap()).unwrap();
}

fn said(agent: &crate::Agent) -> Vec<(String, MoveReached)> {
    let table = agent.last_routes().unwrap();
    moves::reports(&table, &*agent.apps).into_iter().map(|r| (r.id.into(), r.reached)).collect()
}

fn worker_runs(runtime: &MemoryRuntime) -> bool {
    runtime.processes().unwrap() == [("prj_1.rev_1.worker".to_owned(), ProcessStatus::Running)]
}

fn agent(data: &TempDir, runtime: &Arc<MemoryRuntime>) -> crate::Agent {
    stranded(data, Arc::clone(runtime)).with_clock(Arc::new(ManualClock::at(NOW)))
}

#[test]
fn builds_an_app_moving_here_but_runs_it_only_once_it_has_arrived() {
    let data = TempDir::new("agent-move-arriving");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = agent(&data, &runtime);
    part(&data, &json!({"part": "arriving", "id": "mov_1"}));
    let _ = agent.run_once();
    assert!(runtime.processes().unwrap().is_empty(), "built here, and run nowhere here yet");
    assert_eq!(said(&agent), [("mov_1".to_owned(), MoveReached::Staged)], "its build is here");
    let refused = agent.apps.wake(SHOP).unwrap_err();
    assert_eq!(refused, "prj_1/rev_1 is moving between servers: it is not woken here");
    assert!(runtime.processes().unwrap().is_empty());
    part(&data, &json!({"part": "arrived", "id": "mov_1"}));
    let _ = agent.run_once();
    assert!(worker_runs(&runtime), "arrived: it runs here");
    assert_eq!(said(&agent), [("mov_1".to_owned(), MoveReached::Running)]);
}

#[test]
fn stops_an_app_leaving_here_and_says_so_once_the_router_has_let_go_of_it() {
    let data = TempDir::new("agent-move-leaving");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = agent(&data, &runtime);
    let _ = agent.run_once();
    assert!(worker_runs(&runtime));
    part(&data, &json!({"part": "leaving", "id": "mov_1"}));
    router_sends_to(&data, &[SHOP]);
    let _ = agent.run_once();
    assert!(runtime.processes().unwrap().is_empty(), "a worker takes no requests: it stops at once");
    assert_eq!(said(&agent), [], "the router still sends to it");
    assert!(!agent.apps.stopped(SHOP));
    router_sends_to(&data, &[]);
    assert_eq!(
        said(&agent),
        [("mov_1".to_owned(), MoveReached::Stopped)],
        "let go of, and nothing of it runs"
    );
    part(&data, &json!({"part": "forwarding", "id": "mov_1", "to": "203.0.113.2"}));
    let _ = agent.run_once();
    assert!(runtime.processes().unwrap().is_empty(), "moved: nothing of it runs here");
    assert_eq!(said(&agent), [], "the router forwards: nothing to say");
}

#[test]
fn says_nothing_stopped_while_the_router_says_nothing() {
    let data = TempDir::new("agent-move-no-router");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = agent(&data, &runtime);
    part(&data, &json!({"part": "leaving", "id": "mov_1"}));
    let _ = agent.run_once();
    assert_eq!(said(&agent), [], "no word from the router: it may still send to it");
}

/// Makes shop's build here a static site: files the router serves, and no process to run.
fn static_site(data: &TempDir) {
    let spec = weft_domain::DeploySpec::empty(weft_domain::ConfigKind::Vercel);
    std::fs::write(data.path().join("builds/prj_1/rev_1.deploy.json"), serde_json::to_vec(&spec).unwrap())
        .unwrap();
}

#[test]
fn says_a_static_site_that_has_arrived_runs_here_once_its_files_are_here() {
    let data = TempDir::new("agent-move-static");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = agent(&data, &runtime);
    static_site(&data);
    part(&data, &json!({"part": "arriving", "id": "mov_1"}));
    let _ = agent.run_once();
    assert_eq!(said(&agent), [("mov_1".to_owned(), MoveReached::Staged)], "its files are here");
    part(&data, &json!({"part": "arrived", "id": "mov_1"}));
    let _ = agent.run_once();
    assert!(
        runtime.processes().unwrap().is_empty(),
        "a static site has nothing to run: the router serves its files"
    );
    assert_eq!(said(&agent), [("mov_1".to_owned(), MoveReached::Running)], "else its move never ends");
}
