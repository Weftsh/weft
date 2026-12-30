//! A job handed to this server before its routing table routes the app (`specs/tla/BackgroundJobs.tla`): its delivery
//! waits for the table, against a router that answers by the table on disk, as the real one does.

use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use weft_adapter_fakes::ScriptedRunner;
use weft_contracts::RoutingTable;
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::claimed::beside_a_job::{SOON, routing};
use crate::claimed::tests::{agent_of, answering};

/// An agent handed one delivery for each of `hosts` at its first claim, each the only attempt its job has, beside a
/// router; with what each reaches: the paths the app was sent, and the reports the control plane was.
struct Handed {
    agent: Agent,
    sent: Arc<Mutex<Vec<String>>>,
    reports: Receiver<Value>,
}

fn handed(data: &TempDir, hosts: &[&str]) -> Handed {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let (table, seen) = (data.path().join("routes.json"), Arc::clone(&sent));
    let router = answering(move |first, _| {
        let path = first.split(' ').nth(1).unwrap().to_owned();
        // Each delivery's path is its host's.
        let host = path.trim_start_matches('/');
        let table: RoutingTable = serde_json::from_slice(&std::fs::read(&table).unwrap()).unwrap();
        if !table.every_route().any(|route| route.host == host) {
            return (503, "This app is stopped by its team.".to_owned());
        }
        seen.lock().unwrap().push(path);
        (200, String::new())
    });
    let delivery = |host: &&str| {
        json!({"job": format!("bgj_{host}"), "project": "shop", "host": host, "path": format!("/{host}"),
            "payload": "{}", "attempt": 1, "key": "wak1.x", "lease_seconds": 330})
    };
    let deliveries = json!({"deliveries": hosts.iter().map(delivery).collect::<Vec<_>>()}).to_string();
    let (reporting, reports) = channel();
    let control_plane = answering(move |first, body| {
        if first.contains("/report ") {
            reporting.send(serde_json::from_str(body).unwrap()).unwrap();
            return (200, "{}".to_owned());
        }
        (200, deliveries.clone())
    });
    let mut agent = agent_of(data, &control_plane, ScriptedRunner::default(), Arc::default());
    agent.deliverer = Arc::new(Deliverer::new(data.path().to_path_buf(), &router));
    Handed { agent, sent, reports }
}

fn write(data: &TempDir, table: &Value) {
    let (at, temp) = (data.path().join("routes.json"), data.path().join("routes.next"));
    std::fs::write(&temp, table.to_string()).unwrap();
    std::fs::rename(temp, at).unwrap();
}

/// What a server's table has of an app that is not to run: a stop names it, a takedown leaves nothing.
fn stopped() -> Value {
    json!({"routes": [], "stopped": [{"project": "prj_1", "number": 1, "hosts": ["shop.weft.test"]}]})
}

/// The app's route where a private project's is.
fn private(mut table: Value) -> Value {
    table["private"] = std::mem::replace(&mut table["routes"], json!([]));
    table
}

#[test]
fn a_job_handed_out_before_its_app_is_routed_here_keeps_its_only_attempt_for_the_app() {
    let taken_down = json!({"routes": []});
    let arrived = json!({"part": "arrived", "id": "mov_1"});
    for (before, after) in [
        (stopped(), routing("rev_2", None)),
        (taken_down.clone(), routing("rev_2", None)),
        (stopped(), private(routing("rev_2", None))),
        (taken_down, routing("rev_2", Some(arrived))),
    ] {
        let data = TempDir::new("agent-job-before-route");
        write(&data, &before);
        let handed = handed(&data, &["shop.weft.test"]);
        let under_way = handed.agent.deliver_jobs(None).unwrap();
        // ast-grep-ignore: test-limit-counts-a-halt (a real time, in which none may come)
        let early = handed.reports.recv_timeout(Duration::from_millis(300));
        assert!(early.is_err(), "reported before the app was routed: {early:?}, {before}");
        write(&data, &after);
        let report = Limit::of(SOON).recv(&handed.reports).expect("never reported");
        assert_eq!((&report["attempt"], &report["status"]), (&json!(1), &json!(200)), "{after}");
        under_way.into_iter().for_each(|delivery| delivery.join().unwrap());
        assert_eq!(*handed.sent.lock().unwrap(), ["/shop.weft.test"], "sent once");
        let notes = handed.agent.apps.notes();
        let lines = notes.lock().unwrap();
        let [line] = lines.as_slice() else { panic!("one line for the project's logs: {lines:?}") };
        assert_eq!((line.project.as_str(), line.revision.as_str()), ("prj_1", "rev_2"), "{}", line.text);
    }
}

#[test]
fn a_job_of_an_app_that_is_routed_waits_for_no_other() {
    let data = TempDir::new("agent-job-beside-unrouted");
    write(&data, &routing("rev_1", None));
    let handed = handed(&data, &["docs.weft.test", "shop.weft.test"]);
    let under_way = handed.agent.deliver_jobs(None).unwrap();
    let first = Limit::of(SOON).recv(&handed.reports).expect("never reported");
    assert_eq!(first["status"], 200, "the app that is routed answered first: {first}");
    assert_eq!(*handed.sent.lock().unwrap(), ["/shop.weft.test"]);
    // ast-grep-ignore: test-limit-counts-a-halt (a real time, in which none may come)
    let other = handed.reports.recv_timeout(Duration::from_millis(100));
    assert!(other.is_err(), "the other waits");
    assert!(under_way.iter().any(|delivery| !delivery.is_finished()));
}

#[test]
fn a_job_whose_app_is_never_routed_here_is_sent_nowhere_and_its_report_says_why() {
    let data = TempDir::new("agent-job-never-routed");
    write(&data, &stopped());
    let mut handed = handed(&data, &["shop.weft.test"]);
    Arc::get_mut(&mut handed.agent.deliverer).unwrap().routed_within = Duration::from_secs(1);
    let under_way = handed.agent.deliver_jobs(None).unwrap();
    under_way.into_iter().for_each(|delivery| delivery.join().unwrap());
    let report = Limit::of(SOON).recv(&handed.reports).expect("never reported");
    let why = "this server's routing table did not route shop.weft.test within 1 s";
    assert_eq!(
        (&report["attempt"], &report["status"], &report["why"]),
        (&json!(1), &json!(null), &json!(why))
    );
    assert!(handed.sent.lock().unwrap().is_empty());
}
