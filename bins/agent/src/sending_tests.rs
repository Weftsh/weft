//! What the agent says of its apps beside its claims (`specs/tla/AgentReports.tla`), against a control plane that answers
//! each kind of it when the test says so.

use std::collections::{BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use weft_adapter_fakes::MemoryRuntime;
use weft_ports::{CommandError, CommandOutcome, CommandRunner, CommandSpec};
use weft_testkit::TempDir;

use super::Report;
use crate::Agent;
use crate::claimed::beside_a_job::{SOON, assigned, build, routed, routing, soon, stays};
use crate::claimed::tests::{agent_of, answering};

const METRICS: &str = "/v1/agent/metrics";
const DISK: &str = "/v1/agent/disk";
const APPS: &str = "/v1/agent/apps";
const CLAIM: &str = "/v1/agent/claim";
const THREE: [&str; 3] = [METRICS, DISK, APPS];

/// The control plane: its table, the builds it has to give, and what it was asked, in order.
#[derive(Default)]
struct Plane {
    table: Mutex<Value>,
    builds: Mutex<VecDeque<&'static str>>,
    /// The calls it does not answer for as long as they are here, and those it answers with 503.
    holds: Mutex<BTreeSet<&'static str>>,
    fails: Mutex<BTreeSet<&'static str>>,
    asked: Mutex<Vec<(String, Value)>>,
    /// How long a report of a job takes.
    report_takes: Duration,
    /// Holds the apps' states from when a build is handed out.
    holds_states_with_a_build: bool,
    closing: AtomicBool,
}

impl Plane {
    fn answer(&self, first: &str, sent: &str) -> (u16, String) {
        let path = first.split(' ').nth(1).unwrap().split('?').next().unwrap().to_owned();
        let sent: Value = serde_json::from_str(sent).unwrap_or_default();
        self.asked.lock().unwrap().push((path.clone(), sent));
        while self.holds.lock().unwrap().contains(path.as_str()) && !self.closing.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        if self.fails.lock().unwrap().contains(path.as_str()) {
            return (503, json!({"code": "unavailable", "message": "away"}).to_string());
        }
        if path == CLAIM
            && let Some(revision) = self.builds.lock().unwrap().pop_front()
        {
            if self.holds_states_with_a_build {
                self.holds.lock().unwrap().insert(APPS);
            }
            let mut job = assigned(revision);
            job["id"] = json!(format!("job_{revision}"));
            return (200, json!({ "job": job }).to_string());
        }
        if let Some(job) =
            path.strip_prefix("/v1/agent/jobs/job_").and_then(|job| job.strip_suffix("/report"))
        {
            std::thread::sleep(self.report_takes);
            *self.table.lock().unwrap() = routing(job, None);
        }
        (
            200,
            if path == "/v1/agent/routes" { self.table.lock().unwrap().to_string() } else { "{}".to_owned() },
        )
    }

    /// What it was sent to `path`.
    fn sent(&self, path: &str) -> Vec<Value> {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|(asked, _)| asked == path).map(|(_, sent)| sent.clone()).collect()
    }

    /// The revisions whose state it was told of, by call.
    fn told_of(&self) -> Vec<String> {
        self.sent(APPS).iter().map(|sent| sent["apps"][0]["revision"].as_str().unwrap().to_owned()).collect()
    }

    fn was_asked_all_three(&self) -> bool {
        THREE.iter().all(|path| !self.sent(path).is_empty())
    }
}

/// Every command of a build takes this long.
struct Slow(Duration);

impl CommandRunner for Slow {
    fn run(&self, _spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        std::thread::sleep(self.0);
        let output_tail = String::new();
        Ok(CommandOutcome { succeeded: true, exit_code: Some(0), timed_out: false, output_tail })
    }
}

/// A server that serves rev_1, whose router counted a visit to it, so there is something to say of each kind.
fn server(name: &str, plane: Plane) -> (TempDir, Arc<Plane>, Agent) {
    server_with(name, plane, Slow(Duration::ZERO))
}

fn server_with(name: &str, plane: Plane, runner: Slow) -> (TempDir, Arc<Plane>, Agent) {
    let data = TempDir::new(name);
    build(&data, "rev_1");
    build(&data, "rev_2");
    *plane.table.lock().unwrap() = routing("rev_1", None);
    let plane = Arc::new(plane);
    let answers = Arc::clone(&plane);
    let url = answering(move |first, sent| answers.answer(first, sent));
    let agent = agent_of(&data, &url, runner, Arc::new(MemoryRuntime::default()));
    visited(&data, &agent, 1);
    (data, plane, agent)
}

/// Its router counted `visits` this minute, and goes on being fresh for the test.
fn visited(data: &TempDir, agent: &Agent, visits: u64) {
    let now = agent.apps.now().as_millis();
    let totals = weft_domain::MinuteTotals { requests: visits, ..Default::default() };
    let minute = json!({"app": "prj_1/rev_1", "minute": now - now % 60_000, "totals": totals});
    let load = json!({"generation": 1, "at": now + 60_000, "minutes": [minute]});
    std::fs::write(data.path().join("load.json"), load.to_string()).unwrap();
}

/// The agent's own loops beside `meanwhile`, stopped once that is over, however it ends.
fn runs(agent: &Agent, plane: &Plane, meanwhile: impl FnOnce(&AtomicBool)) {
    struct Ends<'a>(&'a AtomicBool, &'a Plane);
    impl Drop for Ends<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
            self.1.closing.store(true, Ordering::SeqCst);
        }
    }
    let stop = &AtomicBool::new(false);
    std::thread::scope(|scope| {
        let _ends = Ends(stop, plane);
        scope.spawn(|| agent.run_until(stop));
        meanwhile(stop);
    });
}

#[test]
fn a_build_right_after_another_is_claimed_while_nothing_said_of_the_last_one_is_answered() {
    let plane = Plane {
        builds: Mutex::new(VecDeque::from(["rev_2", "rev_3"])),
        holds: Mutex::new(BTreeSet::from(THREE)),
        ..Plane::default()
    };
    let (_data, plane, agent) = server("agent-sending-next", plane);
    runs(&agent, &plane, |_| {
        soon("the second build waited for an answer", || routed(&agent, "rev_3"));
        soon("one of the three was held back by another", || plane.was_asked_all_three());
        assert_eq!(THREE.map(|path| plane.sent(path).len()), [1, 1, 1], "one of each kind at a time");
    });
}

/// The thread beside a job says what the apps are doing, and is waited for as the job's work ends and as its report does.
#[test]
fn neither_a_build_nor_its_report_waits_until_the_apps_states_are_taken() {
    // Longer than between two reads of the table beside it.
    let long = Duration::from_millis(400);
    for (slow, build_takes, report_takes) in
        [("build", long, Duration::ZERO), ("report", Duration::ZERO, long)]
    {
        let builds = Mutex::new(VecDeque::from(["rev_2"]));
        let plane = Plane { builds, report_takes, holds_states_with_a_build: true, ..Plane::default() };
        let (data, plane, agent) = server_with("agent-sending-beside", plane, Slow(build_takes));
        runs(&agent, &plane, |_| {
            soon("no build was handed out", || plane.holds.lock().unwrap().contains(APPS));
            // A first visit, so there is something to say beside the job.
            let said = plane.sent(APPS).len();
            let app = json!({"mode": "running", "last_visit": agent.apps.now().as_millis()});
            let load = json!({"generation": 1, "at": agent.apps.now().as_millis() + 60_000, "apps": {"prj_1/rev_1": app}});
            std::fs::write(data.path().join("load.json"), load.to_string()).unwrap();
            soon("nothing was said beside the job", || plane.sent(APPS).len() > said);
            assert!(routed(&agent, "rev_1"), "the {slow} was over before that");
            soon("the new build waited for the apps' states", || routed(&agent, "rev_2"));
        });
    }
}

#[test]
fn what_is_asked_for_meanwhile_goes_once_after_it_with_what_there_is_to_say_then() {
    let plane = Plane { holds: Mutex::new(BTreeSet::from(THREE)), ..Plane::default() };
    let (data, plane, agent) = server("agent-sending-again", plane);
    agent.with_senders(|| {
        agent.sync().unwrap();
        soon("not all three were sent", || plane.was_asked_all_three());
        for visits in 2..5 {
            visited(&data, &agent, visits);
            agent.sync().unwrap();
        }
        *plane.table.lock().unwrap() = routing("rev_2", None);
        agent.sync().unwrap();
        assert!(stays(|| THREE.iter().all(|path| plane.sent(path).len() == 1)), "two of a kind at once");
        plane.holds.lock().unwrap().clear();
    });
    assert_eq!(plane.told_of(), ["rev_1", "rev_2"], "the newest, once");
    let visits = |sent: &Value| sent["minutes"][0]["totals"]["requests"].as_u64();
    assert_eq!(plane.sent(METRICS).iter().map(visits).collect::<Vec<_>>(), [Some(1), Some(4)]);
    let wrote = |sent: &Value| sent["apps"][0]["revision"].as_str().map(str::to_owned);
    assert_eq!(
        plane.sent(DISK).iter().map(wrote).collect::<Vec<_>>(),
        [Some("rev_1".to_owned()), Some("rev_2".to_owned())]
    );
}

#[test]
fn what_was_not_taken_goes_with_the_next_ask_and_holds_back_no_other_kind() {
    for failing in THREE {
        let plane = Plane { fails: Mutex::new(BTreeSet::from([failing])), ..Plane::default() };
        let (_data, plane, agent) = server("agent-sending-fails", plane);
        let counts = || THREE.map(|path| plane.sent(path).len());
        assert_eq!(agent.run_once(), Ok(None));
        assert_eq!(counts(), [1, 1, 1], "{failing} failed");
        plane.fails.lock().unwrap().clear();
        assert!(stays(|| counts() == [1, 1, 1]), "nobody asked for it");
        assert_eq!(agent.run_once(), Ok(None));
        assert_eq!(counts(), THREE.map(|path| if path == failing { 2 } else { 1 }), "{failing} goes again");
        assert_eq!(plane.sent(failing)[0], plane.sent(failing)[1]);
        assert_eq!(agent.run_once(), Ok(None));
        assert_eq!(plane.sent(failing).len(), 2, "it was taken");
    }
}

/// Its server is to read offline (decision 1416): each of the three is a sign that it can be given work.
#[test]
fn an_agent_that_cannot_take_its_routing_table_sends_none_of_the_three() {
    let plane = Plane { fails: Mutex::new(BTreeSet::from(["/v1/agent/routes"])), ..Plane::default() };
    let (data, plane, agent) = server("agent-sending-no-table", plane);
    // It was given one before, and serves by it.
    std::fs::write(data.path().join("routes.json"), routing("rev_1", None).to_string()).unwrap();
    runs(&agent, &plane, |_| {
        soon("the table was not asked for again", || plane.sent("/v1/agent/routes").len() > 3);
        assert_eq!(THREE.map(|path| plane.sent(path).len()), [0, 0, 0]);
        plane.fails.lock().unwrap().clear();
        soon("nothing was said once it had its table", || plane.was_asked_all_three());
    });
}

#[test]
fn a_server_whose_claim_gets_no_answer_still_says_all_three() {
    let plane = Plane { holds: Mutex::new(BTreeSet::from([CLAIM])), ..Plane::default() };
    let (_data, plane, agent) = server("agent-sending-claim-waits", plane);
    runs(&agent, &plane, |_| {
        soon("the claim waits, and so did the three", || {
            !plane.sent(CLAIM).is_empty() && plane.was_asked_all_three()
        });
    });
}

/// A job may go on long after the agent was told to stop, and the senders with it.
#[test]
fn an_agent_told_to_stop_still_says_what_its_last_job_did() {
    let plane = Plane {
        builds: Mutex::new(VecDeque::from(["rev_2"])),
        report_takes: Duration::from_millis(300),
        ..Plane::default()
    };
    let (_data, plane, agent) = server("agent-sending-stops", plane);
    runs(&agent, &plane, |stop| {
        soon("the build was not reported", || !plane.sent("/v1/agent/jobs/job_rev_2/report").is_empty());
        stop.store(true, Ordering::SeqCst);
    });
    assert_eq!(plane.told_of().last().map(String::as_str), Some("rev_2"));
}

#[test]
fn the_senders_leave_once_nobody_is_left_to_ask_though_the_turn_panicked() {
    let (_data, plane, agent) = server("agent-sending-panics", Plane::default());
    let began = Instant::now();
    let turn = std::panic::AssertUnwindSafe(|| {
        agent.with_senders(|| {
            agent.sending.ask(Report::States);
            std::panic::resume_unwind(Box::new("a turn panicked"));
        });
    });
    assert!(std::panic::catch_unwind(turn).is_err());
    assert!(began.elapsed() < SOON);
    assert!(plane.sent(CLAIM).is_empty());
}
