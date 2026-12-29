use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_contracts::{CALLERS_FILE, CALLERS_HELD_FILE, CallProject, CallerPorts, Calls};
use weft_domain::{Service, ServiceKind};
use weft_ports::{ProcessSpec, Runtime};
use weft_testkit::TempDir;

use super::*;

fn worker(revision: &str) -> WantedProcess {
    let service =
        Service { name: "worker".to_owned(), kind: ServiceKind::Worker, command: "node work.js".to_owned() };
    WantedProcess {
        id: format!("prj_1.{revision}.worker"),
        project: "prj_1".to_owned(),
        revision: revision.to_owned(),
        service,
    }
}

/// Apps on a runtime whose apps call each other, as runc's do, waiting `within` for the router.
fn apps(data: &TempDir, within: Duration) -> (Apps, Arc<MemoryRuntime>) {
    let runtime = Arc::new(MemoryRuntime::default());
    runtime.take_calls();
    let mut apps = Apps::new(
        data.path().to_path_buf(),
        Box::new(Arc::clone(&runtime)),
        Duration::from_secs(2),
        Box::new(ManualClock::at(0)),
    );
    apps.callers.wait_for_the_router(within);
    (apps, runtime)
}

/// The router, as the agent sees it: once the agent lists a port, it says it listens on every port listed.
fn router(data: &TempDir) -> std::thread::JoinHandle<()> {
    let data = data.path().to_path_buf();
    std::thread::spawn(move || {
        loop {
            let listed = std::fs::read(data.join(CALLERS_FILE)).unwrap_or_default();
            if serde_json::from_slice::<CallerPorts>(&listed).is_ok_and(|asked| !asked.ports.is_empty()) {
                std::fs::write(data.join(CALLERS_HELD_FILE), listed).unwrap();
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    })
}

fn listed(data: &TempDir) -> Vec<(String, u16)> {
    let listed: CallerPorts =
        serde_json::from_slice(&std::fs::read(data.path().join(CALLERS_FILE)).unwrap_or_default())
            .unwrap_or_default();
    listed.ports.into_iter().map(|given| (given.revision, given.port)).collect()
}

fn calling(names: &[&str]) -> RoutingTable {
    let projects = names
        .iter()
        .map(|name| CallProject { id: format!("prj_{name}"), name: (*name).to_owned() })
        .collect();
    RoutingTable { calls: Some(Calls { projects, ..Calls::default() }), ..RoutingTable::default() }
}

#[test]
fn an_app_calls_its_teams_others_through_its_revisions_port_once_the_router_listens() {
    let data = TempDir::new("agent-calling");
    let (apps, runtime) = apps(&data, Duration::from_secs(5));
    let router = router(&data);
    apps.start(&worker("rev_1")).unwrap();
    router.join().unwrap();
    let calls = runtime.spec("prj_1.rev_1.worker").and_then(|spec| spec.calls).unwrap();
    assert_eq!(listed(&data), [("rev_1".to_owned(), calls.port)]);
    assert_eq!(calls.hosts, data.path().join(weft_adapter_runc::CALLS_HOSTS));
    assert!(calls.hosts.is_file(), "the hosts file is there before the app is shown it");
    assert!(apps.ports_in_use().contains(&calls.port), "no app is given a caller's port to listen on");
}

#[test]
fn an_app_starts_without_calls_when_the_router_does_not_listen_and_says_why() {
    let data = TempDir::new("agent-calling-alone");
    let (apps, runtime) = apps(&data, Duration::from_millis(100));
    apps.start(&worker("rev_1")).unwrap();
    assert_eq!(runtime.spec("prj_1.rev_1.worker").unwrap().calls, None);
    let notes = apps.notes.lock().unwrap().clone();
    let said: Vec<&str> = notes.iter().map(|line| line.text.as_str()).collect();
    assert!(
        said.iter().any(|text| text.contains("without calls") && text.contains("did not listen")),
        "the app's log says why: {said:?}"
    );
}

#[test]
fn a_runtime_whose_apps_cannot_call_each_other_is_given_no_calls() {
    let data = TempDir::new("agent-calling-none");
    let runtime = Arc::new(MemoryRuntime::default());
    let apps = Apps::new(
        data.path().to_path_buf(),
        Box::new(Arc::clone(&runtime)),
        Duration::from_secs(2),
        Box::new(ManualClock::at(0)),
    );
    apps.start(&worker("rev_1")).unwrap();
    assert_eq!(runtime.spec("prj_1.rev_1.worker").unwrap().calls, None);
    assert!(apps.follow_calls(&calling(&["api"]), &BTreeSet::new(), ["rev_2"].into_iter()).is_empty());
    assert!(listed(&data).is_empty() && !data.path().join(weft_adapter_runc::CALLS_HOSTS).exists());
}

#[test]
fn names_the_teams_projects_and_gives_each_starting_revision_its_port_at_once() {
    let data = TempDir::new("agent-calling-names");
    let (apps, _) = apps(&data, Duration::from_millis(100));
    let problems = apps.follow_calls(
        &calling(&["api", "web"]),
        &BTreeSet::new(),
        ["rev_1", "rev_2", "rev_1"].into_iter(),
    );
    assert!(problems.is_empty(), "{problems:?}");
    let revisions: Vec<String> = listed(&data).into_iter().map(|(revision, _)| revision).collect();
    assert_eq!(
        revisions,
        ["rev_1", "rev_2"],
        "every revision about to start, before any waits for the router"
    );
    let said = std::fs::read_to_string(data.path().join(weft_adapter_runc::CALLS_HOSTS)).unwrap();
    assert!(said.ends_with("127.0.0.1 api.internal\n127.0.0.1 web.internal\n"), "{said}");
}

/// `specs/tla/CallerPorts.tla`: a port is taken back only once its app's forwarder has stopped, and a frozen app, whose
/// processes have stopped but which is still routed here, keeps its own.
#[test]
fn takes_a_port_back_once_its_revision_neither_runs_nor_is_routed_here() {
    let data = TempDir::new("agent-calling-back");
    let (apps, runtime) = apps(&data, Duration::from_millis(100));
    apps.follow_calls(&calling(&[]), &BTreeSet::new(), ["rev_1", "rev_2"].into_iter());
    let running = ProcessSpec {
        id: "prj_1.rev_1.worker".to_owned(),
        command: "node work.js".to_owned(),
        build: data.path().to_path_buf(),
        dir: data.path().to_path_buf(),
        env: Vec::new(),
        limits: weft_domain::AppLimits::for_environment(weft_domain::EnvTarget::Preview),
        image: None,
        toolchain: Vec::new(),
        calls: None,
        service: None,
    };
    runtime.start(&running).unwrap();
    let frozen = BTreeSet::from([weft_contracts::Upstreams::key("prj_1", "rev_2")]);
    apps.follow_calls(&calling(&[]), &frozen, std::iter::empty());
    let revisions: Vec<String> = listed(&data).into_iter().map(|(revision, _)| revision).collect();
    assert_eq!(revisions, ["rev_1", "rev_2"], "one runs, the other is routed here, frozen");
    runtime.stop("prj_1.rev_1.worker").unwrap();
    apps.follow_calls(&calling(&[]), &frozen, std::iter::empty());
    let revisions: Vec<String> = listed(&data).into_iter().map(|(revision, _)| revision).collect();
    assert_eq!(revisions, ["rev_2"], "the one that stopped and is no longer routed gives its port back");
}
