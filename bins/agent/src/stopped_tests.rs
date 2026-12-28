//! A stopped project on a server, as `specs/tla/ProjectStop.tla` has it: each test is a step that model takes, or one of
//! its broken versions, which is named.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use weft_adapter_fakes::{MemoryRuntime, ScriptedRunner};
use weft_ports::{CommandError, CommandOutcome, CommandRunner, CommandSpec, Runtime};
use weft_testkit::TempDir;

use crate::Agent;
use crate::claimed::beside_a_job::{assigned, build, routing, running, soon, stays};
use crate::claimed::tests::{agent_of, answering};

const LONG: Duration = Duration::from_secs(10);
const WORKER: &str = "prj_1.rev_1.worker";

/// A table that names prj_1's stop `number`, which `starts_with` is to end.
pub(super) fn stopped(number: u64, starts_with: Option<&str>) -> Value {
    let mut stop = json!({"project": "prj_1", "number": number});
    if let Some(revision) = starts_with {
        stop["starts_with"] = json!(revision);
    }
    json!({"routes": [], "stopped": [stop]})
}

/// The control plane as an agent sees it: the tables it reads, the job its next claim gets, and the words it sent.
#[derive(Default)]
pub(super) struct Plane {
    table: Mutex<Value>,
    /// Answered before `table`, once each: what a slower read brings.
    pub(super) older: Mutex<Vec<Value>>,
    words: Mutex<Vec<Value>>,
    /// Claims are held, as with nothing to do.
    holds: AtomicBool,
}

impl Plane {
    pub(super) fn with(table: Value) -> (Arc<Self>, String) {
        let plane = Arc::new(Self { table: Mutex::new(table), ..Self::default() });
        let says = Arc::clone(&plane);
        let url = answering(move |first, sent| {
            if first.contains(weft_contracts::APPS_ROUTE.1) {
                let word: Value = serde_json::from_str(sent).unwrap();
                says.words.lock().unwrap().push(word.get("stopped").cloned().unwrap_or_else(|| json!([])));
            }
            let held = Instant::now();
            while first.contains("/agent/claim ")
                && says.holds.load(Ordering::SeqCst)
                && held.elapsed() < LONG
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            if first.contains("/agent/routes") && !says.older.lock().unwrap().is_empty() {
                return (200, says.older.lock().unwrap().remove(0).to_string());
            }
            (200, says.table.lock().unwrap().to_string())
        });
        (plane, url)
    }

    pub(super) fn says(&self, table: Value) {
        *self.table.lock().unwrap() = table;
    }

    /// Whether its last word names prj_1's stop `number`.
    fn told_of(&self, number: u64) -> bool {
        self.words.lock().unwrap().last() == Some(&json!([{"project": "prj_1", "number": number}]))
    }
}

/// A command that says that it began, and ends when the test says.
struct Held {
    began: Sender<()>,
    ends: Mutex<Receiver<()>>,
}

impl Held {
    fn new() -> (Self, Receiver<()>, Sender<()>) {
        let ((began, begins), (end, ends)) = (channel(), channel());
        (Self { began, ends: Mutex::new(ends) }, begins, end)
    }
}

impl CommandRunner for Held {
    fn run(&self, _spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        self.began.send(()).unwrap();
        self.ends.lock().unwrap().recv_timeout(LONG).unwrap();
        let output_tail = String::new();
        Ok(CommandOutcome { succeeded: true, exit_code: Some(0), timed_out: false, output_tail })
    }
}

pub(super) fn numbers(agent: &Agent) -> Vec<u64> {
    agent.ended().iter().map(|ended| ended.number).collect()
}

/// Has the agent's loops end when a test does, also one that fails.
struct Stops<'a>(&'a AtomicBool, &'a Plane);

impl Drop for Stops<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
        self.1.holds.store(false, Ordering::SeqCst);
    }
}

/// How `agent` ended a build of `revision`.
fn built(agent: &Agent, revision: &str) -> Result<(), String> {
    let job = serde_json::from_value(assigned(revision)).unwrap();
    let crate::Turn::Worked(done) = agent.do_claimed(&job).unwrap() else { panic!("no job was done") };
    done.outcome
}

fn refused(outcome: Result<(), String>) -> bool {
    outcome.is_err_and(|why| why.starts_with("the app was stopped, so this deployment does not start"))
}

/// `must-fail-queued`.
#[test]
fn a_build_of_a_stopped_project_is_refused_before_anything_of_it_runs() {
    let (data, runtime) = (TempDir::new("agent-stopped-build"), Arc::new(MemoryRuntime::default()));
    let (_plane, url) = Plane::with(stopped(1, Some("rev_9")));
    let runner = Arc::new(ScriptedRunner::default());
    let mut agent = agent_of(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime));
    agent.runner = Arc::clone(&runner) as _;
    agent.sync().unwrap();
    assert!(refused(built(&agent, "rev_2")));
    assert_eq!(runner.ran(), Vec::<String>::new(), "it was compiled");
    assert!(runtime.processes().unwrap().is_empty());
}

/// `must-fail-compiling` and `must-fail-building`: the stop comes while it compiles.
#[test]
fn a_build_that_is_under_way_as_its_project_stops_starts_nothing_and_holds_the_word_up_until_it_ended() {
    let (data, runtime) = (TempDir::new("agent-stopped-meanwhile"), Arc::new(MemoryRuntime::default()));
    build(&data, "rev_1");
    let (plane, url) = Plane::with(routing("rev_1", None));
    let (runner, begins, end) = Held::new();
    let agent = agent_of(&data, &url, runner, Arc::clone(&runtime));
    agent.sync().unwrap();
    let started = Arc::new(Mutex::new(Vec::new()));
    let starts = Arc::clone(&started);
    runtime.as_started(move |id| starts.lock().unwrap().push(id.to_owned()));
    std::thread::scope(|scope| {
        let working = scope.spawn(|| built(&agent, "rev_2"));
        begins.recv_timeout(LONG).unwrap();
        plane.says(stopped(1, None));
        soon("what ran was not ended while a build ran", || {
            agent.keep_house();
            running(&runtime).is_empty()
        });
        assert!(stays(|| numbers(&agent).is_empty()), "it compiles");
        end.send(()).unwrap();
        assert!(refused(working.join().unwrap()));
    });
    assert_eq!(*started.lock().unwrap(), Vec::<String>::new(), "it was started");
    assert_eq!(numbers(&agent), [1], "nothing is left once the job has ended");
}

/// The stop comes after its last look: it ends once it has stood its check, and until then nothing is said.
#[test]
fn a_build_that_started_as_its_project_was_stopped_is_ended_after_its_check() {
    let (data, runtime) = (TempDir::new("agent-stopped-started"), Arc::new(MemoryRuntime::default()));
    let (plane, url) = Plane::with(json!({"routes": []}));
    let agent = Arc::new(agent_of(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime)));
    agent.sync().unwrap();
    let (stops, seen) = (Arc::downgrade(&agent), Arc::new(AtomicU32::new(0)));
    let (says, starts) = (Arc::clone(&plane), Arc::clone(&seen));
    runtime.as_started(move |_| {
        says.says(stopped(1, None));
        let agent = stops.upgrade().unwrap();
        agent.read_again().unwrap();
        assert!(numbers(&agent).is_empty(), "it is being started");
        starts.fetch_add(1, Ordering::SeqCst);
    });
    assert!(refused(built(&agent, "rev_2")));
    assert_eq!(seen.load(Ordering::SeqCst), 1);
    assert!(runtime.processes().unwrap().is_empty(), "it runs on");
    assert_eq!(numbers(&agent), [1]);
}

/// `must-fail-unasked`: the table this server had is from before the deploy was noted.
#[test]
fn the_deployment_that_is_to_start_the_project_is_built_and_started_and_holds_no_word_up() {
    let (data, runtime) = (TempDir::new("agent-stopped-starter"), Arc::new(MemoryRuntime::default()));
    let (plane, url) = Plane::with(stopped(1, None));
    let agent = agent_of(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime));
    agent.sync().unwrap();
    plane.says(stopped(1, Some("rev_2")));
    let job: weft_contracts::AssignedJob = serde_json::from_value(assigned("rev_2")).unwrap();
    agent.apps.building("prj_1/rev_2".to_owned());
    agent.work(&job, &mut crate::work::Worked::default()).unwrap();
    assert_eq!(running(&runtime), ["rev_2"]);
    agent.apps.keep_routed(false);
    assert_eq!((running(&runtime), numbers(&agent)), (vec!["rev_2".to_owned()], vec![1]));
    // Stopped again before it was live: it is one more thing to end.
    plane.says(stopped(2, None));
    agent.read_again().unwrap();
    agent.apps.keep_routed(false);
    assert!(numbers(&agent).is_empty(), "it runs still");
}

/// A server that runs a worker of prj_1, whose claims are held: nothing but a clock of its own makes it speak.
#[test]
fn says_that_nothing_is_left_within_seconds_and_with_every_word_after_it_while_its_claim_is_held() {
    let (data, runtime) = (TempDir::new("agent-stopped-word"), Arc::new(MemoryRuntime::default()));
    build(&data, "rev_1");
    let (plane, url) = Plane::with(routing("rev_1", None));
    let agent = agent_of(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime));
    let place = Mutex::new(None);
    let stop = &AtomicBool::new(false);
    std::thread::scope(|scope| {
        let loops = scope.spawn(|| agent.run_until(stop));
        let stops = Stops(stop, &plane);
        soon("the worker never ran", || !running(&runtime).is_empty());
        // A command cron of it runs as it is stopped, which goes on to its end.
        *place.lock().unwrap() = agent.crons.running.take("prj_1", "npm run bill");
        plane.says(stopped(3, None));
        soon("the worker was not ended", || running(&runtime).is_empty());
        plane.holds.store(true, Ordering::SeqCst);
        std::thread::sleep(Duration::from_secs(1));
        assert!(!plane.told_of(3), "a command cron of it runs");
        let words = plane.words.lock().unwrap().len();
        drop(place.lock().unwrap().take());
        soon("it was not said while the claim is held", || plane.told_of(3));
        assert!(plane.words.lock().unwrap().len() > words);
        drop(stops);
        loops.join().unwrap().unwrap();
    });
    // Another word, for a reason of its own, says it again.
    build(&data, "rev_5");
    let mut other = stopped(3, None);
    other["routes"] = json!([{"host": "blog.weft.test", "project": "prj_2", "revision": "rev_5",
        "environment": "production"}]);
    std::fs::create_dir_all(data.path().join("builds/prj_2")).unwrap();
    let spec = |project: &str| data.path().join(format!("builds/{project}/rev_5.deploy.json"));
    std::fs::rename(spec("prj_1"), spec("prj_2")).unwrap();
    plane.says(other);
    let before = plane.words.lock().unwrap().len();
    agent.run_once().unwrap();
    assert!(plane.words.lock().unwrap().len() > before && plane.told_of(3));
    // An agent started again says it at once, and one that is started says it no more.
    plane.words.lock().unwrap().clear();
    let again = agent_of(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime));
    again.run_once().unwrap();
    assert!(plane.told_of(3));
    plane.says(json!({"routes": []}));
    again.run_once().unwrap();
    assert_eq!(plane.words.lock().unwrap().last(), Some(&json!([])));
}

#[test]
fn says_nothing_where_the_runtime_cannot_tell_what_runs_or_lists_a_process_that_crashed() {
    let (data, runtime) = (TempDir::new("agent-stopped-unlisted"), Arc::new(MemoryRuntime::default()));
    build(&data, "rev_1");
    let (plane, url) = Plane::with(routing("rev_1", None));
    let agent = agent_of(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime));
    agent.sync().unwrap();
    runtime.cannot_list(Some("no answer"));
    plane.says(stopped(1, None));
    agent.sync().unwrap();
    assert!(numbers(&agent).is_empty(), "nobody knows what runs");
    runtime.exit(WORKER, Some(1), "boom");
    runtime.cannot_list(None);
    assert!(numbers(&agent).is_empty(), "it crashed, and is listed still");
    agent.sync().unwrap();
    assert_eq!(numbers(&agent), [1]);
}

/// `must-fail-house`: a pass over the apps by the table before waits for another app, and has a worker to start after it.
/// The next pass goes by the stop, and waits for the other app too, which holds no word up.
#[test]
fn says_nothing_while_what_an_older_table_routed_is_about_to_start_and_waits_for_no_other_app() {
    let (data, runtime) = (TempDir::new("agent-stopped-house"), Arc::new(MemoryRuntime::default()));
    build(&data, "rev_1");
    let builds = data.path().join("builds");
    std::fs::create_dir_all(builds.join("prj_0")).unwrap();
    std::fs::copy(builds.join("prj_1/rev_1.deploy.json"), builds.join("prj_0/rev_0.deploy.json")).unwrap();
    let other = json!({"host": "blog.weft.test", "project": "prj_0", "revision": "rev_0",
        "environment": "production"});
    let beside = |mut table: Value| {
        table["routes"].as_array_mut().unwrap().push(other.clone());
        table
    };
    let (plane, url) = Plane::with(beside(routing("rev_1", None)));
    let agent = agent_of(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime));
    let (begun, begins) = channel();
    let (go, goes) = channel::<()>();
    let goes = Mutex::new(goes);
    runtime.as_started(move |id| {
        if id.starts_with("prj_0") {
            begun.send(()).unwrap();
            goes.lock().unwrap().recv_timeout(LONG).unwrap();
        }
    });
    agent.read_again().unwrap();
    std::thread::scope(|scope| {
        let house = scope.spawn(|| agent.apps.keep_routed(false));
        begins.recv_timeout(LONG).unwrap();
        plane.says(beside(stopped(1, None)));
        agent.read_again().unwrap();
        assert!(stays(|| numbers(&agent).is_empty()), "its worker is to start next");
        go.send(()).unwrap();
        house.join().unwrap();
        assert_eq!(running(&runtime), ["rev_0", "rev_1"]);
        assert!(numbers(&agent).is_empty(), "the worker runs");

        agent.table_for_the_house();
        runtime.exit("prj_0.rev_0.worker", Some(1), "boom");
        let house = scope.spawn(|| agent.apps.keep_routed(false));
        begins.recv_timeout(LONG).unwrap();
        assert_eq!(numbers(&agent), [1], "the other app is slow to start");
        go.send(()).unwrap();
        house.join().unwrap();
    });
}

#[test]
fn a_frozen_app_that_is_stopped_leaves_no_snapshot_and_no_visitor_wakes_it() {
    let (data, runtime) = (TempDir::new("agent-stopped-frozen"), Arc::new(MemoryRuntime::default()));
    build(&data, "rev_1");
    let (plane, url) = Plane::with(routing("rev_1", None));
    let agent = agent_of(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime));
    agent.sync().unwrap();
    agent.apps.freeze("prj_1/rev_1").unwrap();
    let kept = || std::fs::read_dir(data.path().join("snapshots")).unwrap().count();
    assert_eq!(kept(), 1);
    plane.says(stopped(1, None));
    agent.read_again().unwrap();
    assert!(numbers(&agent).is_empty(), "it is frozen still");
    // Nor by an agent that started again, and has not gone over the apps yet.
    let again = agent_of(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime));
    assert!(numbers(&again).is_empty(), "it is frozen still");
    agent.sync().unwrap();
    assert_eq!((kept(), numbers(&agent)), (0, vec![1]));
    // A router that has the table before asks for it.
    let why = agent.apps.wake("prj_1/rev_1").unwrap_err();
    assert_eq!(why, "prj_1/rev_1 was stopped by its team: it is not woken here");
    assert!(runtime.processes().unwrap().is_empty());
}

#[test]
fn a_one_off_command_runs_for_a_stopped_project_and_holds_no_word_up() {
    let (data, runtime) = (TempDir::new("agent-stopped-run"), Arc::new(MemoryRuntime::default()));
    build(&data, "rev_1");
    let (_plane, url) = Plane::with(stopped(1, None));
    let (runner, begins, end) = Held::new();
    let agent = agent_of(&data, &url, runner, Arc::clone(&runtime));
    agent.sync().unwrap();
    let work = json!({"kind": "run", "project": "prj_1", "revision": "rev_1", "command": "npm run migrate"});
    let job = serde_json::from_value(json!({"id": "job_9", "work": work, "lease_seconds": 30})).unwrap();
    std::thread::scope(|scope| {
        let working = scope.spawn(|| agent.do_claimed(&job));
        begins.recv_timeout(LONG).unwrap();
        assert_eq!(numbers(&agent), [1]);
        end.send(()).unwrap();
        assert!(matches!(working.join().unwrap(), Ok(crate::Turn::Worked(done)) if done.outcome.is_ok()));
    });
}
