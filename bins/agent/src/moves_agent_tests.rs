//! The agent's part in a move (decision 0071), as its reconcile loop, its wake and its reports carry it out on a
//! server with shop's worker built (`stranded`: the last routing table, read from disk).

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Value, json};
use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_contracts::{MoveReached, RouterLoad};
use weft_ports::{ProcessStatus, Runtime};
use weft_testkit::TempDir;

use super::{started_on, stranded};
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
    router_holds(data, routed, &[]);
}

/// The same, and the moves it holds requests for.
fn router_holds(data: &TempDir, routed: &[&str], moves: &[&str]) {
    let named = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<BTreeSet<_>>();
    let load = RouterLoad { at: NOW, routed: named(routed), holding: named(moves), ..RouterLoad::default() };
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

/// `LiveWherePlaced` of `specs/tla/Moves.tla`, for an agent that has not looked at its table once: until 24 December
/// 2026 it took what it had not read yet for "nothing moves", and ran the app beside its other server's.
#[test]
fn an_agent_started_again_wakes_no_moving_app_before_its_first_turn() {
    for moving in ["leaving", "arriving"] {
        let data = TempDir::new("agent-move-started-again");
        let runtime = Arc::new(MemoryRuntime::default());
        let before = agent(&data, &runtime);
        let _ = before.run_once();
        before.apps.freeze(SHOP).unwrap();
        drop(before);
        part(&data, &json!({"part": moving, "id": "mov_1"}));
        let agent = started_on(&data, Arc::clone(&runtime), "http://127.0.0.1:1");
        let refused = agent.apps.wake(SHOP).expect_err(moving);
        assert_eq!(refused, "prj_1/rev_1 is moving between servers: it is not woken here");
        assert!(!worker_runs(&runtime), "{moving}");
    }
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

/// Production and the preview it was promoted from, one revision, with each one's part here.
fn promoted(data: &TempDir, production: &Value, preview: &Value) {
    let route = |host: &str, environment: &str, moving: &Value| {
        json!({"host": host, "project": "prj_1", "revision": "rev_1", "environment": environment,
               "moving": moving})
    };
    let routes = [
        route("shop.weft.test", "production", production),
        route("idea--shop.preview.test", "preview", preview),
    ];
    std::fs::write(data.path().join("routes.json"), json!({ "routes": routes }).to_string()).unwrap();
}

/// What a promoted preview's drain did until 22 December 2026: with the previews leaving, production's worker was
/// stopped and its web process left dead once it crashed, and the move waited for a router that never let go.
#[test]
fn keeps_running_what_production_and_a_leaving_preview_share_and_says_the_preview_let_go_of() {
    let data = TempDir::new("agent-move-shared");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = agent(&data, &runtime);
    let _ = agent.run_once();
    let leaving = json!({"part": "leaving", "id": "mov_1"});
    for (production, preview) in [(&Value::Null, &leaving), (&leaving, &Value::Null)] {
        promoted(&data, production, preview);
        router_holds(&data, &[SHOP], &[]);
        let _ = agent.run_once();
        assert!(worker_runs(&runtime), "the other still runs it here");
        assert_eq!(said(&agent), [], "the router has not said it holds the move's requests");
        router_holds(&data, &[SHOP], &["mov_1"]);
        assert_eq!(said(&agent), [("mov_1".to_owned(), MoveReached::Stopped)]);
        runtime.stop("prj_1.rev_1.worker").unwrap();
        let _ = agent.run_once();
        assert!(worker_runs(&runtime), "ended meanwhile, it is started again");
    }
    // The other leaves too: now it is stopped, and said to be once the router sends it nothing.
    let gone = json!({"part": "forwarding", "id": "mov_1", "to": "203.0.113.2"});
    promoted(&data, &json!({"part": "leaving", "id": "mov_2"}), &gone);
    router_holds(&data, &[SHOP], &["mov_2"]);
    let _ = agent.run_once();
    assert!(!worker_runs(&runtime), "nothing here runs it any more");
    assert_eq!(said(&agent), [], "a request may be on its way to it yet");
    router_holds(&data, &[], &["mov_2"]);
    assert_eq!(said(&agent), [("mov_2".to_owned(), MoveReached::Stopped)]);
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
