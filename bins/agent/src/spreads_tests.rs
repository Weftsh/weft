//! A production spread from its home (decision 0178), as this server's agent runs it.

use std::sync::Arc;

use serde_json::json;
use weft_adapter_fakes::MemoryRuntime;
use weft_ports::{ProcessStatus, Runtime};
use weft_testkit::TempDir;

use super::*;
use crate::tests::stranded;

/// Routes shop's production here: spread from `home`, or with no home named, this server as its home.
fn routed(data: &TempDir, home: Option<&str>) {
    let mut route = json!({"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"});
    if let Some(home) = home {
        route["spread_from"] = json!(home);
    }
    std::fs::write(data.path().join("routes.json"), json!({"routes": [route]}).to_string()).unwrap();
}

fn worker_runs(runtime: &MemoryRuntime) -> bool {
    runtime.processes().unwrap() == [("prj_1.rev_1.worker".to_owned(), ProcessStatus::Running)]
}

#[test]
fn a_spread_leaves_its_worker_to_its_home_and_runs_it_once_it_is_the_home() {
    let data = TempDir::new("agent-spread-worker");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = stranded(&data, Arc::clone(&runtime));
    routed(&data, Some("srv_home"));
    let _ = agent.run_once();
    assert!(runtime.processes().unwrap().is_empty(), "its worker runs at its home alone");
    routed(&data, None);
    let _ = agent.run_once();
    assert!(worker_runs(&runtime), "a failover made this server its home: its worker runs here");
    routed(&data, Some("srv_home"));
    let _ = agent.run_once();
    assert!(runtime.processes().unwrap().is_empty(), "a spread again: its worker stops");
}

#[test]
fn names_each_app_spread_here_and_none_this_server_is_home_to() {
    let table: RoutingTable = serde_json::from_value(json!({"routes": [
        {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production",
         "spread_from": "srv_home"},
        {"host": "shop.example.com", "project": "prj_1", "revision": "rev_1", "environment": "production",
         "spread_from": "srv_home"},
        {"host": "blog.weft.test", "project": "prj_2", "revision": "rev_2", "environment": "production"},
        {"host": "a--shop.preview.test", "project": "prj_1", "revision": "rev_3", "environment": "preview"}
    ]}))
    .unwrap();
    assert_eq!(spread_here(&table).into_iter().collect::<Vec<_>>(), ["prj_1/rev_1"]);
}

#[test]
fn a_replica_listens_once_the_router_is_told_where_and_not_while_it_is_left_out() {
    let data = TempDir::new("agent-spread-listens");
    let agent = stranded(&data, Arc::new(MemoryRuntime::default()));
    assert!(!agent.apps.listens("prj_1", "rev_1"));
    agent.apps.listening().insert("prj_1.rev_1.web.1".to_owned(), ("prj_1/rev_1".to_owned(), 41_000));
    assert!(agent.apps.listens("prj_1", "rev_1"));
    assert!(!agent.apps.listens("prj_1", "rev_2"), "another revision's replica is not this one's");
    agent.apps.down().insert("prj_1.rev_1.web.1".to_owned());
    assert!(!agent.apps.listens("prj_1", "rev_1"), "left out of what the router is sent: not serving");
}

#[test]
fn a_spread_built_here_starts_its_web_alone() {
    let data = TempDir::new("agent-spread-launch");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = stranded(&data, Arc::clone(&runtime));
    let spec = agent.apps.spec("prj_1", "rev_1").unwrap();
    agent.apps.launch(("prj_1", "rev_1"), &spec, 1, crate::tests::LIVE, true, None).unwrap();
    assert!(runtime.processes().unwrap().is_empty(), "built as a spread: its worker is its home's");
    agent.apps.launch(("prj_1", "rev_1"), &spec, 1, crate::tests::LIVE, false, None).unwrap();
    assert!(worker_runs(&runtime), "built at its home: its worker starts");
}
