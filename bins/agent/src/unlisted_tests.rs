//! A runtime that cannot say what runs: a server short of memory for a moment, a runtime service starting again.
//! Everything it holds may still be running, and each caller does what is right when that is so.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_contracts::RoutingTable;
use weft_domain::{AppLimits, ConfigKind, DeploySpec, EnvTarget, Service, ServiceKind};
use weft_ports::{ProcessSpec, ProcessStatus, Runtime};
use weft_testkit::TempDir;

use super::*;

const WEB: &str = "prj_1.rev_1.web";
const WORKER: &str = "prj_1.rev_1.worker";

/// An app of a web process and a worker, built here and routed to, its web process running since the agent before.
struct Server {
    data: TempDir,
    runtime: Arc<MemoryRuntime>,
    apps: Apps,
    table: RoutingTable,
}

impl Server {
    fn new() -> Self {
        let data = TempDir::new("agent-unlisted");
        let build = data.path().join("builds/prj_1/rev_1");
        std::fs::create_dir_all(&build).unwrap();
        let mut spec = DeploySpec::empty(ConfigKind::Procfile);
        for (name, kind) in [("web", ServiceKind::Web), ("worker", ServiceKind::Worker)] {
            spec.services.push(Service { name: name.to_owned(), command: "serve".to_owned(), kind });
        }
        std::fs::write(build.with_extension("deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
        let runtime = Arc::new(MemoryRuntime::default());
        runtime
            .start(&ProcessSpec {
                id: WEB.to_owned(),
                command: "serve".to_owned(),
                build: build.clone(),
                dir: build,
                env: Vec::new(),
                limits: AppLimits::for_environment(EnvTarget::Production),
                image: None,
                toolchain: Vec::new(),
                calls: None,
            })
            .unwrap();
        // Long enough for nothing: an app started again fails at once, and is seen to.
        let clock = Box::new(ManualClock::at(1_000));
        let running = Box::new(Arc::clone(&runtime));
        let apps = Apps::new(data.path().to_path_buf(), running, Duration::from_millis(1), clock);
        apps.listening().insert(WEB.to_owned(), ("prj_1/rev_1".to_owned(), 3001));
        let table = serde_json::from_value(json!({"routes": [
            {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
        ]}));
        Self { data, runtime, apps, table: table.unwrap() }
    }

    /// Where the router sends the app's requests.
    fn sent(&self) -> Vec<String> {
        let upstreams = std::fs::read(self.data.path().join("upstreams.json")).unwrap();
        let upstreams: Upstreams = serde_json::from_slice(&upstreams).unwrap();
        upstreams.upstreams.into_values().flatten().collect()
    }

    fn running(&self) -> Vec<String> {
        let running =
            |(id, status): (String, ProcessStatus)| (status == ProcessStatus::Running).then_some(id);
        self.runtime.processes().unwrap().into_iter().filter_map(running).collect()
    }
}

#[test]
fn a_turn_not_told_what_runs_starts_stops_and_publishes_nothing_new() {
    let server = Server::new();
    assert_eq!(server.apps.reconcile(&server.table), Vec::<String>::new());
    assert_eq!(
        (server.sent(), server.running()),
        (vec!["127.0.0.1:3001".to_owned()], vec![WEB.into(), WORKER.into()])
    );
    server.runtime.cannot_list(Some("cannot allocate memory"));
    server.runtime.exit(WORKER, Some(1), "crashed meanwhile");
    assert_eq!(server.apps.reconcile(&server.table), Vec::<String>::new());
    assert!(server.apps.publish_what_runs().unwrap_err().contains("cannot allocate memory"));
    assert_eq!(server.sent(), ["127.0.0.1:3001"], "the web process serves on");
    assert_eq!(
        server.runtime.spec(WEB).unwrap().env,
        [],
        "started again, it would have a PORT of the agent's"
    );
    server.runtime.cannot_list(None);
    assert_eq!(server.running(), [WEB]);
    assert_eq!(server.apps.reconcile(&server.table), Vec::<String>::new());
    assert_eq!(server.running(), [WEB, WORKER], "what did exit starts again in the turn that is told so");
    assert_eq!(server.sent(), ["127.0.0.1:3001"]);
}

#[test]
fn an_app_is_never_recorded_frozen_or_stopped_while_it_may_run_on() {
    let server = Server::new();
    server.apps.reconcile(&server.table);
    server.runtime.cannot_list(Some("cannot allocate memory"));
    assert!(server.apps.freeze("prj_1/rev_1").is_err());
    assert!(server.apps.stop_for_disk("prj_1/rev_1", "this server's disk is nearly full").is_err());
    assert!(!server.apps.is_frozen("prj_1", "rev_1") && !server.apps.is_stopped("prj_1", "rev_1"));
    assert_eq!(server.apps.running_apps(), None, "which keeps the disk floor from its build");
    server.runtime.cannot_list(None);
    assert_eq!(server.running(), [WEB, WORKER]);
    server.apps.freeze("prj_1/rev_1").unwrap();
    assert!(server.apps.is_frozen("prj_1", "rev_1") && server.running().is_empty());
}

/// Whoever asks for a frozen app waits for it now, and a freeze left nothing of it running.
#[test]
fn a_frozen_app_wakes_all_the_same() {
    let server = Server::new();
    let builds = server.data.path().join("builds/prj_1");
    let mut spec = server.apps.spec("prj_1", "rev_1").unwrap();
    spec.services.retain(|service| service.kind == ServiceKind::Worker);
    std::fs::write(builds.join("rev_1.deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
    server.apps.freeze("prj_1/rev_1").unwrap();
    server.runtime.cannot_list(Some("cannot allocate memory"));
    server.apps.wake("prj_1/rev_1").unwrap();
    server.runtime.cannot_list(None);
    assert_eq!(server.running(), [WORKER]);
}

#[test]
fn sends_no_line_twice_for_not_having_been_told_what_runs() {
    let server = Server::new();
    server.apps.reconcile(&server.table);
    let sends = || {
        let mut collected = server.apps.collect_logs(1_000);
        let lines: Vec<String> = collected.lines.iter().map(|line| line.text.clone()).collect();
        let all = collected.lines.len();
        server.apps.taken(&mut collected, all);
        lines
    };
    server.runtime.print(WORKER, "one\n");
    assert_eq!(sends(), ["one"]);
    server.runtime.cannot_list(Some("cannot allocate memory"));
    server.runtime.print(WORKER, "two\n");
    assert_eq!(sends(), Vec::<String>::new());
    server.runtime.cannot_list(None);
    assert_eq!(sends(), ["two"]);
}
