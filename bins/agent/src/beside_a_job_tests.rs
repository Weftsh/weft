//! What goes on beside a job, however long it takes (`specs/tla/AppsWhileBuilding.tla`): the routing table reaches the
//! router, the apps are kept running, and moves go on.

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use weft_adapter_fakes::{MemoryRuntime, ScriptedRunner};
use weft_adapter_process::ProcessRuntime;
use weft_contracts::{AssignedJob, RouterLoad};
use weft_ports::{
    CommandError, CommandOutcome, CommandRunner, CommandSpec, ProcessSpec, ProcessStatus, Runtime,
};
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use super::tests::{agent_of, agent_on, answering};
use crate::Agent;

/// Longer than anything here takes: a step that waits on another says so by this.
pub(crate) const SOON: Duration = Duration::from_secs(5);

/// A build command that has started, and ends when the test says.
struct Held {
    started: Sender<()>,
    ends: Mutex<Receiver<()>>,
}

impl CommandRunner for Held {
    fn run(&self, _spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        self.started.send(()).unwrap();
        Limit::of(SOON * 2).recv(&self.ends.lock().unwrap()).unwrap();
        let output_tail = String::new();
        Ok(CommandOutcome { succeeded: true, exit_code: Some(0), timed_out: false, output_tail })
    }
}

/// Production routed to `revision`, with this server's `part` in a move of it, if any.
pub(crate) fn routing(revision: &str, part: Option<Value>) -> Value {
    let mut route = json!({"host": "shop.weft.test", "project": "prj_1", "revision": revision, "environment": "production"});
    if let Some(part) = part {
        route["moving"] = part;
    }
    json!({ "routes": [route] })
}

/// Keeps a build of `revision` in `data` that runs one worker.
pub(crate) fn build(data: &TempDir, revision: &str) {
    build_running(data, revision, "node jobs.js");
}

pub(crate) fn build_running(data: &TempDir, revision: &str, command: &str) {
    let builds = data.path().join("builds/prj_1");
    std::fs::create_dir_all(builds.join(revision)).unwrap();
    let mut spec = weft_domain::DeploySpec::empty(weft_domain::ConfigKind::Procfile);
    spec.services.push(weft_domain::Service {
        name: "worker".to_owned(),
        command: command.to_owned(),
        kind: weft_domain::ServiceKind::Worker,
    });
    std::fs::write(builds.join(format!("{revision}.deploy.json")), serde_json::to_vec(&spec).unwrap())
        .unwrap();
}

fn job(revision: &str) -> AssignedJob {
    serde_json::from_value(assigned(revision)).unwrap()
}

pub(crate) fn assigned(revision: &str) -> Value {
    let work = json!({"kind": "build", "project": "prj_1", "revision": revision, "repo": "acme/shop",
        "branch": "main", "production": true});
    json!({"id": "job_7", "work": work, "lease_seconds": 30})
}

/// Waits until `seen`, or says it never was.
pub(crate) fn soon(what: &str, seen: impl Fn() -> bool) {
    let limit = Limit::of(SOON);
    while !seen() {
        assert!(!limit.is_over(), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Whether `so` holds for a tenth of a second: what waits for a turn that is not given never makes it untrue.
pub(crate) fn stays(so: impl Fn() -> bool) -> bool {
    let since = Instant::now();
    // ast-grep-ignore: test-limit-counts-a-halt (a real time, in which it stays so)
    while so() && since.elapsed() < Duration::from_millis(100) {
        std::thread::yield_now();
    }
    so()
}

/// Keeps house, as the agent does every second, until a pass over the apps has run: one that comes while the thread beside
/// the job writes the table is left out. It stops what no table routes, which this starts to see it by.
fn a_pass_runs(agent: &Agent, runtime: &MemoryRuntime) {
    let runs = runtime.processes().unwrap().remove(0).0;
    let unrouted = ProcessSpec { id: "prj_1.rev_unrouted.worker".to_owned(), ..runtime.spec(&runs).unwrap() };
    runtime.start(&unrouted).unwrap();
    soon("no pass over the apps ran beside the job", || {
        agent.keep_house();
        runtime.spec(&unrouted.id).is_none()
    });
}

/// The workers that run, by revision.
pub(crate) fn running(runtime: &impl Runtime) -> Vec<String> {
    let processes =
        runtime.processes().unwrap().into_iter().filter(|(_, status)| *status == ProcessStatus::Running);
    processes.filter_map(|(id, _)| id.split('.').nth(1).map(str::to_owned)).collect()
}

/// Whether the router's table routes production to `revision`.
pub(crate) fn routed(agent: &Agent, revision: &str) -> bool {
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
            Limit::of(SOON * 2).recv(&answered.lock().unwrap()).unwrap();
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
        Limit::of(SOON).recv(&starts).unwrap();
        *table.lock().unwrap() = routing("rev_0", None);
        soon("the rollback never reached the router while a build ran", || routed(&agent, "rev_0"));
        a_pass_runs(&agent, &runtime);
        assert_eq!(running(&runtime), ["rev_0"], "what the table routes runs, and nothing else");
        runtime.exit("prj_1.rev_0.worker", Some(1), "boom");
        a_pass_runs(&agent, &runtime);
        assert_eq!(running(&runtime), ["rev_0"], "a crashed app waited for the build");

        end.send(()).unwrap();
        Limit::of(SOON).recv(&reported).unwrap();
        a_pass_runs(&agent, &runtime);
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
        Limit::of(SOON).recv(&starts).unwrap();
        // The preview's branch is deleted in the same breath, and nothing keeps it.
        *table.lock().unwrap() = routing("rev_0", None);
        soon("the rollback was never read while a build ran", || asked("rev_0") && routed(&agent, "rev_1"));
        a_pass_runs(&agent, &runtime);
        assert_eq!(running(&runtime), ["rev_1"], "production went down with a rollback, or a preview stayed");
        end.send(()).unwrap();
        assert!(working.join().unwrap().is_ok());
    });
    assert!(routed(&agent, "rev_1"));
    assert_eq!(running(&runtime), ["rev_1"], "the job ended, and nothing has built rev_0 yet");

    std::thread::scope(|scope| {
        let working = scope.spawn(|| agent.run_once());
        Limit::of(SOON).recv(&starts).expect("rev_0 was never asked for");
        a_pass_runs(&agent, &runtime);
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
    let left = Limit::of(SOON).recv(&ends);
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
        Limit::of(SOON).recv(&starts).unwrap();
        *table.lock().unwrap() = leaving;
        // The router holds the app's visitors from here until this server says nothing of it runs.
        soon("the move never reached the router while a build ran", || {
            agent.last_routes().is_some_and(|table| table.routes.iter().all(|route| route.moving.is_some()))
        });
        let now = RouterLoad { at: agent.apps.now().as_millis(), ..RouterLoad::default() };
        std::fs::write(data.path().join("load.json"), serde_json::to_vec(&now).unwrap()).unwrap();
        // Every second, as the agent does: a look that comes while the thread beside the job asks how far the move has
        // got, which takes the app's turn (`Apps::stopped`), leaves the app for the next one.
        soon("the app that leaves was not stopped while a build ran", || {
            agent.keep_house();
            running(&runtime).is_empty()
        });
        soon("the control plane was not told while a build ran", || {
            renewals.lock().unwrap().contains(&json!([{"id": "mov_1", "reached": "stopped"}]))
        });
        end.send(()).unwrap();
        assert!(working.join().unwrap().is_ok());
    });
}

/// A control plane that routes production to rev_1, and what it was sent as log lines.
fn taking_logs() -> (String, Arc<Mutex<String>>) {
    let taken = Arc::new(Mutex::new(String::new()));
    let (table, takes) = (routing("rev_1", None).to_string(), Arc::clone(&taken));
    let url = answering(move |first, sent| {
        if first.contains("/agent/logs ") {
            takes.lock().unwrap().push_str(sent);
        }
        (200, table.clone())
    });
    (url, taken)
}

/// The launch of a new web app waits until the app listens, with that app's turn held: nothing else starts or stops it
/// meanwhile. What every app on the server prints, and how the deploy goes, is sent all the same.
#[test]
fn every_log_line_is_sent_while_a_deploy_waits_for_its_app_to_listen() {
    let data = TempDir::new("agent-logs-beside-a-launch");
    build(&data, "rev_1");
    std::fs::create_dir_all(data.path().join("builds/prj_1/rev_2")).unwrap();
    let (url, taken) = taking_logs();
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = agent_of(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime));
    agent.sync().unwrap();
    let mut spec = weft_domain::DeploySpec::empty(weft_domain::ConfigKind::Procfile);
    let (name, command) = ("web".to_owned(), "node server.js".to_owned());
    spec.services.push(weft_domain::Service { name, command, kind: weft_domain::ServiceKind::Web });

    let _job = agent.working.lock().unwrap();
    std::thread::scope(|scope| {
        let launching = scope.spawn(|| {
            let log = agent.apps.build_logs.start(data.path(), "prj_1", "rev_2", &BTreeMap::new())?;
            agent.apps.launch(("prj_1", "rev_2"), &spec, 1, crate::tests::LIVE, false, Some(&log))
        });
        soon("the new app never started", || runtime.spec("prj_1.rev_2.web").is_some());
        let port =
            runtime.spec("prj_1.rev_2.web").unwrap().env.iter().find(|(name, _)| name == "PORT").cloned();
        // Every second, however many pass before the app listens.
        for line in ["a visitor came", "and another"] {
            runtime.print("prj_1.rev_1.worker", &format!("{line}\n"));
            agent.keep_house();
            assert!(taken.lock().unwrap().contains(line), "{line:?} was not sent");
            assert!(!launching.is_finished(), "{line:?} waited for the launch to end");
        }
        let progress = format!("step=health sub=Waiting on {}", port.as_ref().unwrap().1);
        assert!(taken.lock().unwrap().contains(&progress), "nobody saw how the deploy was going");
        // The app listens, and the deploy goes on.
        let _listens = std::net::TcpListener::bind(format!("127.0.0.1:{}", port.unwrap().1)).unwrap();
        assert_eq!(launching.join().unwrap(), Ok(()));
    });
}

/// A process that starts again begins its output afresh: what it said as it crashed is sent before that, whichever of the
/// agent's loops comes to it first.
#[test]
fn what_an_app_said_as_it_crashed_is_sent_though_it_starts_again_at_once() {
    type Turn = (&'static str, fn(&Agent));
    let turns: [Turn; 2] = [("house", Agent::keep_house), ("claim", |agent| agent.sync().unwrap())];
    for (turn, takes_its_turn) in turns {
        let data = TempDir::new(&format!("agent-crash-lines-{turn}"));
        build_running(
            &data,
            "rev_1",
            "test -e crashed && exec sleep 60; until test -e now; do sleep 0.01; done; touch crashed; echo it broke; exit 1",
        );
        let (url, taken) = taking_logs();
        let runtime = Arc::new(ProcessRuntime::new(data.path().join("processes")).unwrap());
        let agent = agent_on(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime));
        agent.sync().unwrap();
        assert_eq!(running(&runtime), ["rev_1"]);
        std::fs::write(data.path().join("builds/prj_1/rev_1/now"), "").unwrap();
        soon("it never crashed", || running(&runtime).is_empty());

        let _job = agent.working.lock().unwrap();
        takes_its_turn(&agent);
        assert_eq!(running(&runtime), ["rev_1"], "it was not started again by the {turn} loop");
        assert!(taken.lock().unwrap().contains("it broke"), "nobody was told why it crashed: {turn} loop");
    }
}

/// What the table asks for starts at once, however long the control plane takes over the lines the others printed.
#[test]
fn a_rollback_starts_though_the_control_plane_is_slow_to_take_lines() {
    let data = TempDir::new("agent-rollback-slow-logs");
    build(&data, "rev_1");
    build(&data, "rev_2");
    let table = Arc::new(Mutex::new(routing("rev_2", None).to_string()));
    let (routes, slow) = (Arc::clone(&table), Arc::new(Mutex::new(())));
    let taking = Arc::clone(&slow);
    let url = answering(move |first, _| {
        if first.contains("/agent/logs ") {
            drop(taking.lock().unwrap());
        }
        (200, routes.lock().unwrap().clone())
    });
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = agent_of(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime));
    agent.sync().unwrap();
    runtime.print("prj_1.rev_2.worker", "it serves\n");
    *table.lock().unwrap() = routing("rev_1", None).to_string();
    std::thread::scope(|scope| {
        let held = slow.lock().unwrap();
        let turn = scope.spawn(|| agent.sync());
        soon("the rollback waited for the lines", || runtime.spec("prj_1.rev_1.worker").is_some());
        drop(held);
        turn.join().unwrap().unwrap();
    });
}
