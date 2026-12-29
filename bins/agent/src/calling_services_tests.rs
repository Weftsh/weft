//! An app's services, from the routing table to what its processes are started with (decision 2051).

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_contracts::{CALLERS_FILE, CALLERS_HELD_FILE, CallerPorts, ServiceCallerPort};
use weft_domain::{ConfigKind, DeploySpec, Service, ServiceKind};
use weft_ports::{ProcessCalls, Runtime};
use weft_testkit::TempDir;

use super::*;

const APP: &str = "prj_1/rev_1";

/// A server with one app, which has a worker, and a router that says it listens on what the agent lists.
pub(super) struct Server {
    data: TempDir,
    pub(super) apps: Apps,
    pub(super) runtime: Arc<MemoryRuntime>,
    /// Whether the router is of this release, rather than of one that knows no services.
    pub(super) knows_services: Arc<AtomicBool>,
}

fn callers(data: &Path) -> CallerPorts {
    serde_json::from_slice(&std::fs::read(data.join(CALLERS_FILE)).unwrap_or_default()).unwrap_or_default()
}

/// An agent whose router has answered by its first look, which is the only one it takes.
fn agent(data: &TempDir, runtime: &Arc<MemoryRuntime>, knows_services: &Arc<AtomicBool>) -> Apps {
    let clock = Box::new(ManualClock::at(0));
    let runtime = Box::new(Arc::clone(runtime));
    let mut apps = Apps::new(data.path().to_path_buf(), runtime, Duration::from_secs(2), clock);
    router_beside(&mut apps, data.path(), knows_services);
    apps
}

/// Gives `apps`, whose data is in `data`, that router.
pub(super) fn router_beside(apps: &mut Apps, data: &Path, knows_services: &Arc<AtomicBool>) {
    let (path, knows_services) = (data.to_path_buf(), Arc::clone(knows_services));
    apps.callers.with_router(Duration::ZERO, move || {
        let mut held = callers(&path);
        if !knows_services.load(Ordering::Relaxed) {
            held.services.clear();
        }
        std::fs::write(path.join(CALLERS_HELD_FILE), serde_json::to_vec(&held).unwrap()).unwrap();
    });
}

impl Server {
    pub(super) fn new(name: &str) -> Self {
        let (data, runtime) = (TempDir::new(name), Arc::new(MemoryRuntime::default()));
        runtime.take_calls();
        let build = data.path().join("builds/prj_1/rev_1");
        std::fs::create_dir_all(&build).unwrap();
        let mut spec = DeploySpec::empty(ConfigKind::Procfile);
        let (name, command) = ("worker".to_owned(), "node work.js".to_owned());
        spec.services.push(Service { name, command, kind: ServiceKind::Worker });
        std::fs::write(build.with_extension("deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
        let knows_services = Arc::new(AtomicBool::new(true));
        Self { apps: agent(&data, &runtime, &knows_services), data, runtime, knows_services }
    }

    /// Writes the table and keeps house by it.
    pub(super) fn turn(&self, table: &Value) {
        self.has(table);
        let problems = self.apps.keep_routed(true);
        assert!(problems.is_empty(), "{problems:?}");
    }

    pub(super) fn has(&self, table: &Value) {
        std::fs::write(self.data.path().join("routes.json"), table.to_string()).unwrap();
    }

    fn calls(&self) -> ProcessCalls {
        self.runtime.spec("prj_1.rev_1.worker").expect("it runs").calls.expect("the router listens")
    }

    /// The port inside of each service it was started with.
    fn reaches(&self) -> Vec<u16> {
        self.calls().services.iter().map(|service| service.inside).collect()
    }

    pub(super) fn listed(&self) -> Vec<ServiceCallerPort> {
        callers(self.data.path()).services
    }

    fn said(&self) -> String {
        let notes = self.apps.notes.lock().unwrap();
        notes.iter().map(|line| format!("{}: {}\n", line.process, line.text)).collect()
    }
}

/// A table in which the app is `environment`'s, and each of `links` a service by its name, its port and the environments
/// the app's project is linked to it in. The team has no private network.
pub(super) fn table(environment: &str, links: &[(&str, u16, &[&str])]) -> Value {
    let services: Vec<Value> = links
        .iter()
        .map(|(name, port, linked)| {
            let links: Vec<Value> =
                linked.iter().map(|to| json!({"project": "prj_1", "environment": to})).collect();
            json!({"id": format!("svc_{name}"), "name": name, "port": port, "server": "srv_1", "links": links})
        })
        .collect();
    let route =
        json!({"host": "shop.test", "project": "prj_1", "revision": "rev_1", "environment": environment});
    json!({"routes": [route], "services": {"services": services}})
}

pub(super) const BOTH: &[&str] = &["production", "preview"];

#[test]
fn an_app_starts_with_a_port_for_each_service_it_is_linked_to_and_every_services_name() {
    let server = Server::new("agent-services-linked");
    server.turn(&table("production", &[("db", 5432, BOTH), ("cache", 6379, BOTH), ("other", 5432, &[])]));
    let calls = server.calls();
    let given: Vec<u16> = server.listed().iter().map(|given| given.port).collect();
    assert_eq!(server.reaches(), [5432, 6379]);
    assert_eq!(calls.services.iter().map(|service| service.on_server).collect::<Vec<_>>(), given);
    let said = std::fs::read_to_string(&calls.hosts).unwrap();
    for name in ["db", "cache", "other"] {
        assert!(said.contains(&format!("127.0.0.1 {name}.services.internal\n")), "{said}");
    }
    let in_use = server.apps.ports_in_use();
    assert!(given.iter().all(|port| in_use.contains(port)), "no app is given one to listen on");
    // A second process of the revision, as a replica is.
    let process = |id: &str| {
        let service = server.apps.spec("prj_1", "rev_1").unwrap().services.remove(0);
        let (project, revision) = ("prj_1".to_owned(), "rev_1".to_owned());
        WantedProcess { id: id.to_owned(), project, revision, service }
    };
    assert_eq!(server.apps.calls_for(&process("prj_1.rev_1.web-2")), Some(calls), "on the same ports");
}

#[test]
fn an_app_that_is_not_linked_in_its_environment_gets_no_port() {
    let preview_of_productions = {
        let mut table = table("preview", &[("db", 5432, &["production"])]);
        table["routes"][0]["runs_as_production"] = json!(true);
        table
    };
    for (name, table, reaches) in [
        ("none", table("production", &[("db", 5432, &[])]), &[][..]),
        ("preview", table("preview", &[("db", 5432, &["production"])]), &[]),
        ("production", table("production", &[("db", 5432, &["preview"])]), &[]),
        ("rolled-back", preview_of_productions, &[5432]),
    ] {
        let server = Server::new(&format!("agent-services-{name}"));
        server.turn(&table);
        assert_eq!(server.reaches(), reaches, "{name}");
        assert_eq!(server.listed().len(), reaches.len(), "{name}");
        assert_eq!(server.said(), "", "{name}: nothing to say");
    }
}

/// A router of an earlier release, then one of this.
#[test]
fn an_app_the_router_does_not_listen_for_starts_without_says_so_and_has_it_at_its_next_start() {
    let server = Server::new("agent-services-old-router");
    let linked = table("production", &[("db", 5432, BOTH)]);
    server.knows_services.store(false, Ordering::Relaxed);
    server.turn(&linked);
    assert_eq!(server.reaches(), [0_u16; 0], "it calls the team's other apps all the same");
    let said = server.said();
    assert!(
        said.starts_with("worker: weft: started without a way to db") && said.contains("in time"),
        "{said}"
    );
    server.knows_services.store(true, Ordering::Relaxed);
    server.runtime.stop("prj_1.rev_1.worker").unwrap();
    server.turn(&linked);
    assert_eq!(server.reaches(), [5432]);
}

/// `CallerPortsMC.must-fail-early.cfg`.
#[test]
fn an_unlinked_apps_port_is_taken_back_once_nothing_of_its_revision_runs_or_starts() {
    let server = Server::new("agent-services-unlinked");
    server.turn(&table("production", &[("db", 5432, BOTH)]));
    let given = server.listed();
    let unlinked = table("production", &[("db", 5432, &[])]);
    server.turn(&unlinked);
    assert_eq!(server.listed(), given, "it runs with it");
    server.apps.freeze(APP).unwrap();
    let starting = server.apps.turns.of(APP);
    server.turn(&unlinked);
    assert_eq!(server.listed(), given, "a start that has it may be under way");
    drop(starting);
    server.turn(&unlinked);
    assert_eq!(server.listed(), []);
}

#[test]
fn a_frozen_app_keeps_its_ports_and_wakes_from_its_snapshot_with_them() {
    let server = Server::new("agent-services-frozen");
    let linked = table("preview", &[("db", 5432, BOTH)]);
    server.turn(&linked);
    let (calls, given) = (server.calls(), server.listed());
    server.apps.freeze(APP).unwrap();
    server.turn(&linked);
    assert_eq!(server.listed(), given);
    // And the agent after this one, before it keeps house: the names stay in the file.
    let next = agent(&server.data, &server.runtime, &server.knows_services);
    next.wake(APP).unwrap();
    assert_eq!(server.calls(), calls);
    assert_eq!(server.runtime.restored(), ["prj_1.rev_1.worker"]);
    assert!(std::fs::read_to_string(calls.hosts).unwrap().contains(" db.services.internal\n"));
}

/// No route names it before it is ready: the build says what it is.
#[test]
fn a_fresh_builds_app_has_the_services_of_the_builds_environment() {
    for (production, reaches) in [(true, &[5432][..]), (false, &[6379])] {
        let server = Server::new(&format!("agent-services-built-{production}"));
        let mut links = table("", &[("db", 5432, &["production"]), ("cache", 6379, &["preview"])]);
        links["routes"] = json!([]);
        server.has(&links);
        server.apps.building(APP.to_owned());
        server.apps.built_as(APP.to_owned(), production);
        let spec = server.apps.spec("prj_1", "rev_1").unwrap();
        server.apps.launch(("prj_1", "rev_1"), &spec, 1, crate::tests::LIVE, false, None).unwrap();
        assert_eq!(server.reaches(), reaches, "production: {production}");
        let given = server.listed();
        assert!(server.apps.keep_routed(false).is_empty());
        assert_eq!(server.listed(), given, "kept until a table names it");
    }
}
