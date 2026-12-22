use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_adapter_process::ProcessRuntime;
use weft_contracts::RoutingTable;
use weft_domain::{ConfigKind, DeploySpec, Service, ServiceKind};
use weft_ports::{ProcessStatus, Runtime};
use weft_testkit::TempDir;

use super::super::shipping::Collected;
use super::*;

const WORKER: &str = "prj_1.rev_1.worker";

/// A server that runs one app, of a worker alone, in `runtime`.
struct Server {
    _data: TempDir,
    apps: Apps,
    clock: Arc<ManualClock>,
}

impl Server {
    fn new(runtime: Box<dyn Runtime + Send + Sync>, command: &str) -> Self {
        let data = TempDir::new("agent-last-words");
        let build = data.path().join("builds/prj_1/rev_1");
        std::fs::create_dir_all(&build).unwrap();
        let mut spec = DeploySpec::empty(ConfigKind::Procfile);
        let (name, kind) = ("worker".to_owned(), ServiceKind::Worker);
        spec.services.push(Service { name, command: command.to_owned(), kind });
        std::fs::write(build.with_extension("deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
        std::fs::write(build.with_extension("env.json"), json!({"KEY": "hunter2-and-more"}).to_string())
            .unwrap();
        let clock = Arc::new(ManualClock::at(1_000));
        let now = Box::new(Arc::clone(&clock));
        let apps = Apps::new(data.path().to_path_buf(), runtime, Duration::from_secs(1), now);
        let server = Self { _data: data, apps, clock };
        server.turn();
        server
    }

    fn in_memory() -> (Self, Arc<MemoryRuntime>) {
        let runtime = Arc::new(MemoryRuntime::default());
        (Self::new(Box::new(Arc::clone(&runtime)), "work"), runtime)
    }

    fn turn(&self) {
        self.routes(&["rev_1"]);
    }

    fn routes(&self, revisions: &[&str]) {
        let route = |revision: &&str| json!({"host": "shop.weft.test", "project": "prj_1", "revision": revision, "environment": "production"});
        let table = json!({"routes": revisions.iter().map(route).collect::<Vec<_>>()});
        let table: RoutingTable = serde_json::from_value(table).unwrap();
        assert_eq!(self.apps.reconcile(&table), Vec::<String>::new());
    }

    /// The next lines, the control plane taking them.
    fn sends(&self) -> Vec<String> {
        let collected = self.apps.collect_logs(2_000);
        let lines = texts(&collected);
        self.takes(collected);
        lines
    }

    /// The control plane took all of `collected`.
    fn takes(&self, mut collected: Collected) {
        self.apps.forget_gone(&collected);
        let all = collected.lines.len();
        self.apps.taken(&mut collected, all);
    }
}

fn texts(collected: &Collected) -> Vec<String> {
    collected.lines.iter().map(|line| line.text.clone()).collect()
}

/// On the runtime a laptop has, which empties the output of what it starts as runc's does.
#[test]
fn an_app_that_crashed_and_was_started_again_at_once_has_said_why() {
    let runtime = TempDir::new("agent-last-words-run");
    let crashes_once = "[ -e ran ] && exec sleep 60; touch ran; echo 'boom at hunter2-and-more' >&2; exit 1";
    let server = Server::new(Box::new(ProcessRuntime::new(runtime.path()).unwrap()), crashes_once);
    let runs = |wanted: bool| {
        let started = Instant::now();
        while matches!(&server.apps.listed().unwrap()[..], [(_, ProcessStatus::Running)]) != wanted {
            assert!(started.elapsed() < Duration::from_secs(10), "never {wanted}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    runs(false);
    server.turn();
    runs(true);
    let collected = server.apps.collect_logs(2_000);
    assert_eq!(texts(&collected), ["boom at [redacted]"]);
    let line = &collected.lines[0];
    assert_eq!((line.revision.as_str(), line.process.as_str(), line.at), ("rev_1", "worker", 1_000));
    server.takes(collected);
    assert_eq!(server.sends(), Vec::<String>::new(), "once is enough");
    server.apps.stop(WORKER);
}

#[test]
fn what_a_control_plane_out_of_reach_never_took_outlasts_a_crash_and_a_stop() {
    let (server, runtime) = Server::in_memory();
    runtime.print(WORKER, "one\n");
    assert_eq!(texts(&server.apps.collect_logs(2_000)), ["one"], "and refused");
    runtime.print(WORKER, "two\n");
    runtime.exit(WORKER, Some(1), "one\ntwo\n");
    server.turn();
    runtime.print(WORKER, "three\n");
    server.routes(&[]);
    assert_eq!(runtime.spec(WORKER), None, "stopped, as it is routed no more");
    assert_eq!(server.sends(), ["one", "two", "three"]);
    assert_eq!(server.sends(), Vec::<String>::new());
}

/// Taking lines takes the control plane a while: what was read before it answers says nothing of an output begun since.
#[test]
fn a_restart_while_lines_are_being_sent_loses_none_of_the_new_output() {
    let (server, runtime) = Server::in_memory();
    runtime.print(WORKER, "the first of its two lives\n");
    let being_sent = server.apps.collect_logs(2_000);
    runtime.exit(WORKER, Some(1), "the first of its two lives\n");
    server.turn();
    runtime.print(WORKER, "up again\n");
    server.takes(being_sent);
    let next = server.sends();
    assert!(next.contains(&"up again".to_owned()), "{next:?}");
    assert_eq!(server.sends(), Vec::<String>::new());
}

/// Restored where it was, its output goes on: all of it was sent again after each wake.
#[test]
fn a_frozen_apps_lines_are_not_sent_again_once_it_wakes() {
    let (server, runtime) = Server::in_memory();
    runtime.print(WORKER, "before\n");
    assert_eq!(server.sends(), ["before"]);
    server.apps.freeze("prj_1/rev_1").unwrap();
    assert_eq!(server.sends(), Vec::<String>::new());
    server.apps.wake("prj_1/rev_1").unwrap();
    assert_eq!(runtime.restored(), [WORKER]);
    runtime.print(WORKER, "after\n");
    assert_eq!(server.sends(), ["after"]);
}

/// For days nothing is taken, and the app crashes on, a flood printed each time.
#[test]
fn keeps_the_end_of_each_flood_up_to_a_size_and_says_the_rest_went() {
    let (server, runtime) = Server::in_memory();
    let flood: String = (0..3_000).map(|n| format!("{n} {}\n", "of a long trace ".repeat(8))).collect();
    let crashes = OF_ALL / OF_ONE + 4;
    for _ in 0..crashes {
        runtime.exit(WORKER, Some(1), &flood);
        server.turn();
        server.clock.advance(Duration::from_secs(3_600));
    }
    let lines = server.sends();
    let says: Vec<usize> = (0..lines.len()).filter(|n| lines[*n].contains(" KB before this")).collect();
    assert_eq!((says[0], says.len()), (0, crashes), "each is told of");
    let first = &lines[1..says[1]];
    assert!(first.iter().all(|line| line.ends_with("trace ")) && first.last().unwrap().starts_with("2999 "));
    let kept = |lines: &[String]| lines.iter().map(|line| line.len() + 1).sum::<usize>();
    assert!(kept(first) > OF_ONE - 200 && kept(first) <= OF_ONE, "{}", kept(first));
    assert!(kept(&lines) > OF_ALL - 2 * OF_ONE && kept(&lines) <= OF_ALL + OF_ONE, "{}", kept(&lines));
}
