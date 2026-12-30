//! A report the control plane does not answer is sent again, before anything else is claimed, and holds up nothing
//! else.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use serde_json::json;
use weft_adapter_fakes::{MemoryRuntime, ScriptedRunner};
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use crate::Agent;
use crate::claimed::beside_a_job::{SOON, assigned, build, routed, routing, running, soon};
use crate::claimed::tests::{agent_of, answering};

/// What the control plane was asked, a word each: `claim`, `report` or `renew`.
type Asked = Arc<Mutex<Vec<&'static str>>>;

/// A server whose production is `rev_1`, and a control plane that hands it a build of `rev_2` with its first claim and
/// answers the nth report of it as `report` says: once it is taken, production is `rev_2`.
fn reporting(
    data: &TempDir,
    report: impl Fn(u32) -> (u16, &'static str) + Send + Sync + 'static,
) -> (Agent, Arc<MemoryRuntime>, Asked) {
    build(data, "rev_1");
    let asked = Asked::default();
    let (kept, table) = (Arc::clone(&asked), Mutex::new(routing("rev_1", None)));
    let reports = AtomicU32::new(0);
    let url = answering(move |first, _| {
        let of = |path: &str| first.contains(path);
        if of("/agent/claim ") {
            let mut asked = kept.lock().unwrap();
            let job = if asked.contains(&"claim") { json!({}) } else { json!({"job": assigned("rev_2")}) };
            asked.push("claim");
            return (200, job.to_string());
        }
        if of("/report ") {
            kept.lock().unwrap().push("report");
            let (status, body) = report(reports.fetch_add(1, Ordering::SeqCst));
            if status == 200 {
                *table.lock().unwrap() = routing("rev_2", None);
            }
            return (status, body.to_owned());
        }
        if of("/renew ") {
            kept.lock().unwrap().push("renew");
        }
        (200, table.lock().unwrap().to_string())
    });
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = agent_of(data, &url, ScriptedRunner::default(), Arc::clone(&runtime));
    (agent, runtime, asked)
}

const AWAY: (u16, &str) = (503, r#"{"code":"unavailable","message":"the store is away"}"#);

fn asked(asked: &Asked) -> Vec<&'static str> {
    asked.lock().unwrap().clone()
}

#[test]
fn a_report_that_got_no_answer_is_sent_again_before_anything_more_is_claimed() {
    let data = TempDir::new("agent-owed");
    let (agent, runtime, calls) = reporting(&data, |nth| if nth < 2 { AWAY } else { (200, "{}") });
    for _ in 0..2 {
        assert!(agent.run_once().is_err(), "it was not taken");
        agent.keep_house();
        assert_eq!(running(&runtime), ["rev_1", "rev_2"], "the app it built waits for its answer");
    }
    // An app that crashed meanwhile starts again, as in any other turn.
    runtime.exit("prj_1.rev_1.worker", Some(1), "boom");
    agent.keep_house();
    assert_eq!(running(&runtime), ["rev_1", "rev_2"]);
    let done = agent.run_once().unwrap().expect("the job is done");
    assert_eq!((done.job.as_str(), done.outcome, done.reported), ("job_7", Ok(()), true));
    assert_eq!(
        asked(&calls),
        ["claim", "report", "report", "report"],
        "one build, reported until it is taken"
    );
    assert!(routed(&agent, "rev_2"), "and what follows a report is done");
    assert_eq!(running(&runtime), ["rev_2"]);
    assert_eq!(agent.run_once(), Ok(None));
    assert_eq!(asked(&calls).last(), Some(&"claim"), "and it asks for work again");
}

#[test]
fn a_report_that_is_refused_is_not_sent_again() {
    let taken = r#"{"code":"conflict","message":"this server no longer holds the job's lease"}"#;
    let gone = r#"{"code":"not_found","message":"no job job_7"}"#;
    for (name, refusal) in [("taken", (409, taken)), ("gone", (404, gone))] {
        let data = TempDir::new(&format!("agent-owed-{name}"));
        let (agent, runtime, calls) = reporting(&data, move |nth| if nth == 0 { AWAY } else { refusal });
        assert!(agent.run_once().is_err());
        let told = agent.run_once();
        assert!(told.is_err() || told.is_ok_and(|done| done.is_some_and(|done| !done.reported)));
        assert_eq!(agent.run_once(), Ok(None));
        assert_eq!(asked(&calls), ["claim", "report", "report", "claim"], "{name}");
        assert_eq!(running(&runtime), ["rev_1"], "{name}: what no table routes is stopped");
    }
}

/// The control plane may take a while over a report: the router hears of a rollback meanwhile all the same.
#[test]
fn the_routing_table_is_read_while_a_report_waits_for_its_answer() {
    let data = TempDir::new("agent-owed-slow");
    build(&data, "rev_0");
    build(&data, "rev_1");
    let table = Arc::new(Mutex::new(routing("rev_1", None)));
    let (reporting, reported) = channel();
    let (answer, answered) = channel::<()>();
    let (served, answered, first_report) = (Arc::clone(&table), Mutex::new(answered), AtomicU32::new(0));
    let url = answering(move |first, _| {
        if first.contains("/report ") {
            if first_report.fetch_add(1, Ordering::SeqCst) == 0 {
                return (AWAY.0, AWAY.1.to_owned());
            }
            reporting.send(()).unwrap();
            Limit::of(SOON * 2).recv(&answered.lock().unwrap()).unwrap();
        }
        (200, served.lock().unwrap().to_string())
    });
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = agent_of(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime));
    agent.sync().unwrap();
    assert!(agent.do_claimed(&serde_json::from_value(assigned("rev_2")).unwrap()).is_err());
    std::thread::scope(|scope| {
        let turn = scope.spawn(|| agent.run_once());
        Limit::of(SOON).recv(&reported).expect("it was not reported again");
        *table.lock().unwrap() = routing("rev_0", None);
        soon("a rollback waited for the report's answer", || routed(&agent, "rev_0"));
        answer.send(()).unwrap();
        assert!(turn.join().unwrap().unwrap().is_some());
    });
    assert_eq!(running(&runtime), ["rev_0"]);
}

/// An agent that claims nothing is heard from by nothing else, and its server would read offline, its apps started
/// elsewhere, over one report; and the lease it still holds is what its report is taken by.
#[test]
fn a_server_goes_on_calling_in_and_keeps_the_lease_while_its_report_is_not_answered() {
    let data = TempDir::new("agent-owed-heartbeat");
    let (agent, _, calls) = reporting(&data, |_| AWAY);
    let mut job: weft_contracts::AssignedJob = serde_json::from_value(assigned("rev_2")).unwrap();
    // Renewed every 100 ms.
    job.lease_seconds = 0;
    assert!(agent.do_claimed(&job).is_err());
    calls.lock().unwrap().clear();
    soon("it never called in", || {
        assert!(agent.run_once().is_err());
        asked(&calls).contains(&"renew")
    });
    assert!(!asked(&calls).contains(&"claim"));
}
