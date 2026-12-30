//! What goes over a server's apps, with one of the team's services running beside them: each does to the apps what it does
//! without it, and nothing to the service.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_application::{process_id, replica_id};
use weft_contracts::{RouterLoad, Upstreams};
use weft_domain::{ConfigKind, DeploySpec, Service, ServiceId, ServiceKind};
use weft_ports::{ProcessStatus, Runtime, Usage};
use weft_testkit::TempDir;
use weft_testkit::runtime::{long_running, service};

use super::replicas::ReplicaState;
use super::{Apps, is_service, split_id};

const DATABASE: &str = "svc_1";
const WEB: &str = "prj_1.rev_1.web";
const WEB_2: &str = "prj_1.rev_1.web-2";
const WORKER: &str = "prj_1.rev_1.worker";
const APP: &str = "prj_1/rev_1";

/// A server that runs shop, a web process and a worker, and a database beside it.
struct Server {
    data: TempDir,
    runtime: Arc<MemoryRuntime>,
    clock: Arc<ManualClock>,
    apps: Apps,
}

fn apps(data: &TempDir, runtime: &Arc<MemoryRuntime>, clock: &Arc<ManualClock>) -> Apps {
    let (runtime, now) = (Box::new(Arc::clone(runtime)), Box::new(Arc::clone(clock)));
    Apps::new(data.path().to_path_buf(), runtime, Duration::from_secs(5), now)
}

impl Server {
    fn new() -> Self {
        let server = Self::without_a_service();
        server.runtime.start(&service(DATABASE, server.data.path())).unwrap();
        server
    }

    fn without_a_service() -> Self {
        let data = TempDir::new("agent-beside-a-service");
        let build = data.path().join("builds/prj_1/rev_1");
        std::fs::create_dir_all(&build).unwrap();
        let mut spec = DeploySpec::empty(ConfigKind::Procfile);
        for (name, kind) in [("web", ServiceKind::Web), ("worker", ServiceKind::Worker)] {
            spec.services.push(Service { name: name.to_owned(), command: "serve".to_owned(), kind });
        }
        std::fs::write(build.with_extension("deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
        let (runtime, clock) = (Arc::new(MemoryRuntime::default()), Arc::new(ManualClock::at(1_000)));
        runtime.all_listen_but(&[]);
        let server = Self { apps: apps(&data, &runtime, &clock), data, runtime, clock };
        server.route(&["rev_1"]);
        server.turn();
        server
    }

    /// The table the control plane last sent has production at each of `revisions`.
    fn route(&self, revisions: &[&str]) {
        let route = |revision: &&str| json!({"host": "shop.weft.test", "project": "prj_1", "revision": revision, "environment": "production"});
        let routes: Vec<_> = revisions.iter().map(route).collect();
        let table = json!({"routes": routes, "names": {"prj_1": "shop"}}).to_string();
        std::fs::write(self.data.path().join("routes.json"), table).unwrap();
    }

    /// The router has loaded all it was sent, and nothing is in flight.
    fn router_reports(&self) {
        let load =
            RouterLoad { at: self.apps.now().as_millis(), generation: u64::MAX, ..RouterLoad::default() };
        std::fs::write(self.data.path().join("load.json"), serde_json::to_vec(&load).unwrap()).unwrap();
    }

    fn turn(&self) {
        assert_eq!(self.apps.keep_routed(false), Vec::<String>::new());
    }

    fn running(&self) -> Vec<String> {
        let running =
            |(id, status): (String, ProcessStatus)| (status == ProcessStatus::Running).then_some(id);
        self.runtime.processes().unwrap().into_iter().filter_map(running).collect()
    }

    fn told_the_router(&self) -> Upstreams {
        let told = std::fs::read(self.data.path().join("upstreams.json")).unwrap();
        serde_json::from_slice(&told).unwrap()
    }

    /// The lines waiting for the control plane: the process and the text of each.
    fn lines(&self) -> Vec<(String, String)> {
        let collected = self.apps.collect_logs(2_000);
        collected.lines.into_iter().map(|line| (line.process, line.text)).collect()
    }
}

#[test]
fn a_services_id_is_never_an_app_processs() {
    let ids =
        [process_id("prj_1", "rev_1", "web"), replica_id("prj_1", "rev_1", "web", 2), process_id("", "", "")];
    for id in ids {
        assert!(!is_service(&id) && split_id(&id).is_some() && ServiceId::parse(&id).is_err(), "{id}");
    }
    assert!(is_service(DATABASE) && split_id(DATABASE).is_none());
}

#[test]
fn an_app_no_longer_routed_is_stopped_and_the_service_is_not() {
    let server = Server::new();
    // Under no id a service can have, it is nobody's, and goes too.
    server.runtime.start(&long_running("prj_1.rev_1", &server.data)).unwrap();
    server.route(&[]);
    server.turn();
    server.clock.advance(Duration::from_secs(60));
    server.turn();
    assert_eq!(server.running(), [DATABASE]);
}

#[test]
fn a_service_that_ended_is_left_to_what_runs_it() {
    let server = Server::new();
    server.runtime.exit(DATABASE, Some(1), "out of disk");
    server.turn();
    let listed = server.runtime.processes().unwrap();
    let ended = ProcessStatus::Exited { code: Some(1), output_tail: "out of disk".to_owned() };
    assert!(listed.contains(&(DATABASE.to_owned(), ended)), "neither stopped nor started again: {listed:?}");
}

#[test]
fn freezing_an_app_and_waking_it_leave_the_service_running() {
    let server = Server::new();
    server.apps.freeze(APP).unwrap();
    server.turn();
    assert_eq!(server.running(), [DATABASE]);
    assert_eq!(server.runtime.images().len(), 2, "a snapshot of each of the app's processes alone");
    server.apps.wake(APP).unwrap();
    server.turn();
    assert_eq!(server.running(), [WEB, WORKER, DATABASE]);
    assert_eq!(server.runtime.restored(), [WEB, WORKER]);
}

#[test]
fn the_disk_floor_counts_and_stops_the_app_alone() {
    let server = Server::new();
    server.runtime.print(DATABASE, "ready\n");
    let counted = server.apps.running_outputs().unwrap();
    assert_eq!(counted.into_iter().collect::<Vec<_>>(), [(APP.to_owned(), Some(vec![0, 0]))]);
    assert_eq!(server.apps.running_apps().unwrap().into_iter().collect::<Vec<_>>(), [APP]);
    server.apps.stop_for_disk(APP, "this server's disk is nearly full").unwrap();
    server.turn();
    assert_eq!(server.running(), [DATABASE]);
}

#[test]
fn an_app_gets_a_replica_and_loses_it_beside_the_service() {
    let server = Server::new();
    let replicas = |count| {
        let state = ReplicaState { count, ..ReplicaState::default() };
        server.apps.replica_states().insert(APP.to_owned(), state);
    };
    replicas(2);
    server.turn();
    assert_eq!(server.running(), [WEB, WEB_2, WORKER, DATABASE]);
    replicas(1);
    server.router_reports();
    server.turn();
    server.turn();
    assert_eq!(server.running(), [WEB, WORKER, DATABASE]);
    let known: Vec<String> = server.apps.replica_states().keys().cloned().collect();
    assert_eq!(known, [APP], "a service has no replicas");
}

#[test]
fn what_a_service_was_stopped_for_is_in_no_apps_memory_notes() {
    let server = Server::new();
    server.turn();
    server.runtime.stop_for_memory(DATABASE, true);
    server.runtime.stop_for_memory(WORKER, true);
    server.runtime.exit(WORKER, None, "");
    server.turn();
    let said = server.lines();
    assert!(
        matches!(&said[..], [(of, text)] if of == "memory" && text.contains("shop's worker")),
        "{said:?}"
    );
    let watched: Vec<String> = server.apps.memory.counted().into_keys().collect();
    assert_eq!(watched, [WEB, WORKER], "the service's stops are not kept as an app's");
    assert_eq!(server.running(), [WEB, WORKER, DATABASE]);
}

#[test]
fn the_minutes_counted_are_the_apps_alone() {
    let server = Server::new();
    let used = |cpu_ms| {
        for id in [WEB, DATABASE] {
            server.runtime.set_usage(id, Usage { cpu_ms, memory_mb: 40 });
        }
        server.apps.minutes_to_send(Some(&RouterLoad::default()))
    };
    used(1_000);
    let minutes = used(1_500);
    let counted: Vec<_> = minutes
        .iter()
        .map(|m| (m.project.as_str(), m.revision.as_str(), m.totals.cpu_ms, m.totals.memory_mb))
        .collect();
    assert_eq!(counted, [("prj_1", "rev_1", Some(500), Some(40))]);
}

#[test]
fn no_projects_logs_get_what_a_service_prints() {
    let server = Server::new();
    server.runtime.print(DATABASE, "a customer's query\n");
    server.runtime.print(WORKER, "sent an email\n");
    assert_eq!(server.lines(), [("worker".to_owned(), "sent an email".to_owned())]);
    server.apps.sent(server.apps.collect_logs(2_000));
    assert!(!server.apps.sent.lock().unwrap().contains_key(DATABASE), "nor is it noted as sent");
}

#[test]
fn the_next_agent_takes_the_apps_over_and_leaves_the_service_running_and_reachable() {
    let server = Server::new();
    let port = server.apps.service_port(DATABASE).unwrap();
    server.apps.service_ports().listens(DATABASE).unwrap();
    let told = server.told_the_router().upstreams;
    server.apps.hand_over();
    let next = apps(&server.data, &server.runtime, &server.clock);
    next.publish_what_runs().unwrap();
    assert_eq!(server.told_the_router().upstreams, told);
    assert_eq!(next.keep_routed(false), Vec::<String>::new());
    assert_eq!(server.told_the_router().upstreams, told);
    assert_eq!(server.running(), [WEB, WORKER, DATABASE]);
    let ports = std::fs::read_to_string(server.data.path().join("service-ports.json")).unwrap();
    assert!(ports.contains(&format!("\"{DATABASE}\":{port}")), "the router still finds it: {ports}");
}

#[test]
fn the_router_is_told_the_same_of_an_app_whatever_a_service_beside_it_does() {
    let server = Server::without_a_service();
    let told = server.told_the_router();
    assert_eq!(told.upstreams.keys().collect::<Vec<_>>(), [APP]);
    let same = |when: &str| {
        server.turn();
        server.apps.publish_what_runs().unwrap();
        let now = server.told_the_router();
        assert_eq!(
            (now.upstreams, now.filled_disk),
            (told.upstreams.clone(), told.filled_disk.clone()),
            "{when}"
        );
    };
    server.runtime.start(&service(DATABASE, server.data.path())).unwrap();
    same("it runs");
    server.runtime.exit(DATABASE, Some(1), "out of disk");
    same("it ended");
    server.runtime.stop(DATABASE).unwrap();
    same("it is gone");
}
