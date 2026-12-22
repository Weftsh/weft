//! What goes on beside a job, however long it takes (`specs/tla/AppsWhileBuilding.tla`): the routing table reaches the
//! router, the apps are kept running, and moves go on.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use weft_adapter_fakes::MemoryRuntime;
use weft_contracts::{AssignedJob, RouterLoad};
use weft_ports::{CommandError, CommandOutcome, CommandRunner, CommandSpec, ProcessStatus, Runtime};
use weft_testkit::TempDir;

use super::tests::{agent_of, answering};
use crate::Agent;

/// Longer than anything here takes: a step that waits on another says so by this.
const SOON: Duration = Duration::from_secs(5);

/// A build command that has started, and ends when the test says.
struct Held {
    started: Sender<()>,
    ends: Mutex<Receiver<()>>,
}

impl CommandRunner for Held {
    fn run(&self, _spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        self.started.send(()).unwrap();
        self.ends.lock().unwrap().recv_timeout(SOON * 2).unwrap();
        let output_tail = String::new();
        Ok(CommandOutcome { succeeded: true, exit_code: Some(0), timed_out: false, output_tail })
    }
}

/// Production routed to `revision`, with this server's `part` in a move of it, if any.
fn routing(revision: &str, part: Option<Value>) -> Value {
    let mut route = json!({"host": "shop.weft.test", "project": "prj_1", "revision": revision, "environment": "production"});
    if let Some(part) = part {
        route["moving"] = part;
    }
    json!({ "routes": [route] })
}

/// Keeps a build of `revision` in `data` that runs one worker.
fn build(data: &TempDir, revision: &str) {
    let builds = data.path().join("builds/prj_1");
    std::fs::create_dir_all(builds.join(revision)).unwrap();
    let mut spec = weft_domain::DeploySpec::empty(weft_domain::ConfigKind::Procfile);
    spec.services.push(weft_domain::Service {
        name: "worker".to_owned(),
        command: "node jobs.js".to_owned(),
        kind: weft_domain::ServiceKind::Worker,
    });
    std::fs::write(builds.join(format!("{revision}.deploy.json")), serde_json::to_vec(&spec).unwrap())
        .unwrap();
}

fn job(revision: &str) -> AssignedJob {
    serde_json::from_value(assigned(revision)).unwrap()
}

fn assigned(revision: &str) -> Value {
    let work = json!({"kind": "build", "project": "prj_1", "revision": revision, "repo": "acme/shop",
        "branch": "main", "production": true});
    json!({"id": "job_7", "work": work, "lease_seconds": 30})
}

/// Waits until `seen`, or says it never was.
fn soon(what: &str, seen: impl Fn() -> bool) {
    let asked = Instant::now();
    while !seen() {
        assert!(asked.elapsed() < SOON, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The workers that run, by revision.
fn running(runtime: &MemoryRuntime) -> Vec<String> {
    let processes =
        runtime.processes().unwrap().into_iter().filter(|(_, status)| *status == ProcessStatus::Running);
    processes.filter_map(|(id, _)| id.split('.').nth(1).map(str::to_owned)).collect()
}

/// Whether the router's table routes production to `revision`.
fn routed(agent: &Agent, revision: &str) -> bool {
    agent.last_routes().is_some_and(|table| table.routes.iter().all(|route| route.revision == revision))
}

#[test]
fn a_long_build_holds_up_neither_a_rollback_nor_a_crashed_apps_restart_and_its_own_app_is_left_alone() {
    let data = TempDir::new("agent-beside-a-build");
    build(&data, "rev_0");
    build(&data, "rev_1");
    let table = Arc::new(Mutex::new(routing("rev_1", None)));
    let (reporting, reported) = channel();
    let (answer, answered) = channel::<()>();
    let (served, answered) = (Arc::clone(&table), Mutex::new(answered));
    let url = answering(move |first, _| {
        if first.contains("/report ") {
            reporting.send(()).unwrap();
            answered.lock().unwrap().recv_timeout(SOON * 2).unwrap();
            *served.lock().unwrap() = routing("rev_2", None);
        }
        (200, served.lock().unwrap().to_string())
    });
    let (started, starts) = channel();
    let (end, ends) = channel();
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = agent_of(&data, &url, Held { started, ends: Mutex::new(ends) }, Arc::clone(&runtime));
    agent.sync().unwrap();
    assert_eq!(running(&runtime), ["rev_1"]);

    std::thread::scope(|scope| {
        let working = scope.spawn(|| agent.do_claimed(&job("rev_2")));
        starts.recv_timeout(SOON).unwrap();
        *table.lock().unwrap() = routing("rev_0", None);
        soon("the rollback never reached the router while a build ran", || routed(&agent, "rev_0"));
        agent.keep_house();
        assert_eq!(running(&runtime), ["rev_0"], "what the table routes runs, and nothing else");
        runtime.exit("prj_1.rev_0.worker", Some(1), "boom");
        agent.keep_house();
        assert_eq!(running(&runtime), ["rev_0"], "a crashed app waited for the build");

        end.send(()).unwrap();
        reported.recv_timeout(SOON).unwrap();
        agent.keep_house();
        assert_eq!(running(&runtime), ["rev_0", "rev_2"], "the new app was stopped before it was routed");
        answer.send(()).unwrap();
        assert!(working.join().unwrap().is_ok());
    });
    assert_eq!(running(&runtime), ["rev_2"], "live: what it replaced is stopped");
}

/// Production rolled back to a revision whose build was removed: what was served is served until it is built again.
#[test]
fn a_rollback_to_a_revision_with_no_build_here_costs_no_visitor_an_answer() {
    let data = TempDir::new("agent-rollback-unbuilt");
    build(&data, "rev_1");
    build(&data, "rev_preview");
    let mut was = routing("rev_1", None);
    was["routes"].as_array_mut().unwrap().push(json!({"host": "shop-git-x.weft.test", "project": "prj_1",
        "revision": "rev_preview", "environment": "preview"}));
    let table = Arc::new(Mutex::new(was));
    let served = Arc::clone(&table);
    let url = answering(move |first, sent| {
        let hello: Value = serde_json::from_str(sent).unwrap_or_default();
        // The control plane has it built again once the server says it lacks it (decision 0036).
        if first.contains("/agent/claim ") && hello["missing"][0]["revision"] == "rev_0" {
            return (200, json!({ "job": assigned("rev_0") }).to_string());
        }
        (200, served.lock().unwrap().to_string())
    });
    let (started, starts) = channel();
    let (end, ends) = channel();
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = agent_of(&data, &url, Held { started, ends: Mutex::new(ends) }, Arc::clone(&runtime));
    agent.sync().unwrap();
    assert_eq!(running(&runtime), ["rev_1", "rev_preview"]);
    let asked = |revision: &str| {
        agent.asked_routes().is_some_and(|table| table.routes.iter().all(|route| route.revision == revision))
    };

    std::thread::scope(|scope| {
        let working = scope.spawn(|| agent.do_claimed(&job("rev_2")));
        starts.recv_timeout(SOON).unwrap();
        // The preview's branch is deleted in the same breath, and nothing keeps it.
        *table.lock().unwrap() = routing("rev_0", None);
        soon("the rollback was never read while a build ran", || asked("rev_0") && routed(&agent, "rev_1"));
        agent.keep_house();
        assert_eq!(running(&runtime), ["rev_1"], "production went down with a rollback, or a preview stayed");
        end.send(()).unwrap();
        assert!(working.join().unwrap().is_ok());
    });
    assert!(routed(&agent, "rev_1"));
    assert_eq!(running(&runtime), ["rev_1"], "the job ended, and nothing has built rev_0 yet");

    std::thread::scope(|scope| {
        let working = scope.spawn(|| agent.run_once());
        starts.recv_timeout(SOON).expect("rev_0 was never asked for");
        agent.keep_house();
        assert!(routed(&agent, "rev_1"));
        assert_eq!(running(&runtime), ["rev_1"], "production went down while rev_0 was built");
        end.send(()).unwrap();
        assert!(working.join().unwrap().is_ok());
    });
    assert!(routed(&agent, "rev_0"));
    assert_eq!(running(&runtime), ["rev_0"], "rolled back");
}

/// The agent leaves when its loop does, and systemd starts it again; one that waited here would keep the job's lease,
/// and its server from every other job, for good.
#[test]
fn a_job_that_panics_ends_its_turn() {
    let data = TempDir::new("agent-panicked-job");
    let table = routing("rev_1", None).to_string();
    let url = answering(move |_, _| (200, table.clone()));
    // Nobody takes that its build started, and it panics.
    let (runner, runtime) =
        (Held { started: channel().0, ends: Mutex::new(channel().1) }, Arc::new(MemoryRuntime::default()));
    let agent = agent_of(&data, &url, runner, runtime);
    let (ended, ends) = channel();
    let working = std::thread::spawn(move || {
        let _ended = ended;
        let _ = agent.do_claimed(&job("rev_2"));
    });
    let left = ends.recv_timeout(SOON);
    assert_eq!(left, Err::<(), _>(std::sync::mpsc::RecvTimeoutError::Disconnected), "the turn goes on");
    assert!(working.join().is_err());
}

#[test]
fn a_move_goes_on_while_a_job_runs() {
    let data = TempDir::new("agent-moves-beside-a-build");
    build(&data, "rev_1");
    let leaving = routing("rev_1", Some(json!({"part": "leaving", "id": "mov_1"})));
    let table = Arc::new(Mutex::new(routing("rev_1", None)));
    let (served, renewals) = (Arc::clone(&table), Arc::new(Mutex::new(Vec::new())));
    let renewed = Arc::clone(&renewals);
    let url = answering(move |first, sent| {
        if first.contains("/renew ") {
            let hello: Value = serde_json::from_str(sent).unwrap();
            renewed.lock().unwrap().push(hello["moves"].clone());
        }
        (200, served.lock().unwrap().to_string())
    });
    let (started, starts) = channel();
    let (end, ends) = channel();
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = agent_of(&data, &url, Held { started, ends: Mutex::new(ends) }, Arc::clone(&runtime));
    agent.sync().unwrap();

    std::thread::scope(|scope| {
        let working = scope.spawn(|| agent.do_claimed(&job("rev_2")));
        starts.recv_timeout(SOON).unwrap();
        *table.lock().unwrap() = leaving;
        // The router holds the app's visitors from here until this server says nothing of it runs.
        soon("the move never reached the router while a build ran", || {
            agent.last_routes().is_some_and(|table| table.routes.iter().all(|route| route.moving.is_some()))
        });
        let now = RouterLoad { at: agent.apps.now().as_millis(), ..RouterLoad::default() };
        std::fs::write(data.path().join("load.json"), serde_json::to_vec(&now).unwrap()).unwrap();
        agent.keep_house();
        assert!(running(&runtime).is_empty());
        soon("the control plane was not told while a build ran", || {
            renewals.lock().unwrap().contains(&json!([{"id": "mov_1", "reached": "stopped"}]))
        });
        end.send(()).unwrap();
        assert!(working.join().unwrap().is_ok());
    });
}
