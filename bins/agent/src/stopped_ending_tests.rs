//! When a server holds back the word that nothing is left of a stopped project: a process that is ending still, and a table
//! that cannot be read.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use weft_adapter_fakes::ScriptedRunner;
use weft_adapter_process::ProcessRuntime;
use weft_ports::Runtime;
use weft_testkit::TempDir;

use super::tests::{Plane, numbers, stopped};
use crate::claimed::beside_a_job::{build, build_running, routing, soon, stays};
use crate::claimed::tests::{agent_of, agent_on, answering};

/// A process that is being ended takes its time, and the runtime lists it no more.
#[test]
fn says_nothing_while_a_process_is_being_ended() {
    let data = TempDir::new("agent-stopped-ending");
    build_running(
        &data,
        "rev_1",
        "trap 'while [ ! -e go ]; do sleep 0.05; done; exit' TERM; touch up; while :; do sleep 0.05; done",
    );
    let (plane, url) = Plane::with(routing("rev_1", None));
    let runtime = Arc::new(ProcessRuntime::new(data.path().join("run")).unwrap());
    let agent = agent_on(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime));
    agent.sync().unwrap();
    let made = |name: &str| data.path().join("builds/prj_1/rev_1").join(name).exists();
    soon("the worker never ran", || made("up"));
    plane.says(stopped(1, None));
    agent.read_again().unwrap();
    std::thread::scope(|scope| {
        let house = scope.spawn(|| agent.apps.keep_routed(false));
        soon("the worker was not being ended", || runtime.processes().unwrap().is_empty());
        assert!(stays(|| numbers(&agent).is_empty()), "it was said before the worker had ended");
        std::fs::write(data.path().join("builds/prj_1/rev_1/go"), "").unwrap();
        house.join().unwrap();
        assert_eq!(numbers(&agent), [1]);
    });
}

/// Its server is to read offline (decision 1416), so it calls in with nothing.
#[test]
fn an_agent_that_cannot_read_its_table_asks_for_no_word() {
    let data = TempDir::new("agent-stopped-unread");
    build(&data, "rev_1");
    std::fs::write(data.path().join("routes.json"), stopped(1, None).to_string()).unwrap();
    let words = Arc::new(AtomicU32::new(0));
    let (sent, reads) = (Arc::clone(&words), Arc::new(AtomicBool::new(false)));
    let may = Arc::clone(&reads);
    let url = answering(move |first, _| {
        if first.contains(weft_contracts::APPS_ROUTE.1) {
            sent.fetch_add(1, Ordering::SeqCst);
        }
        let status = if may.load(Ordering::SeqCst) { 200 } else { 500 };
        (status, stopped(1, None).to_string())
    });
    let agent = agent_of(&data, &url, ScriptedRunner::default(), Arc::default());
    agent.read_again().unwrap_err();
    agent.with_senders(|| agent.say_what_ended());
    assert_eq!(words.load(Ordering::SeqCst), 0);
    reads.store(true, Ordering::SeqCst);
    agent.read_again().unwrap();
    agent.with_senders(|| agent.say_what_ended());
    assert_eq!(words.load(Ordering::SeqCst), 1);
}
