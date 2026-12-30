//! `specs/tla/ServiceRuns.tla` where a service goes: only one that is named as deleted loses its data, whatever else the
//! agent is told and wherever it stops, and none is said to be gone while anything of it is here.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use weft_adapter_fakes::ScriptedRunner;
use weft_contracts::ServiceState;
use weft_ports::Runtime;
use weft_testkit::time_that_ran::Limit;
use weft_testkit::traced::{TracedEvent, traced};

use super::*;
use crate::claimed::tests::agent_of;
use crate::services::backing_up::Dump;
use crate::services::running::tests::{DB, Images, Server, said, steps, told};
use crate::services::told::tests::{Plane, SAYS, plane, seconds};
use crate::services::work::tests::{Backed, ends, work};

/// Has the agent hear `answer`, as `tend_services` does.
fn hears(agent: &Agent, answer: &Value) {
    agent.services.told.heard("b".to_owned(), serde_json::from_value(answer.clone()).unwrap());
    agent.services.put_away.told_again();
}

fn runs_db() -> Value {
    json!({ "services": [told(DB, &json!({}))] })
}

fn is_deleted() -> Value {
    json!({ "deleted": [DB] })
}

/// A server whose database runs and holds a table, and the agent there with its thread for it.
fn up(name: &str) -> (Server, Agent, Running) {
    let server = Server::new(name);
    let (agent, mut running) = server.agent();
    hears(&agent, &runs_db());
    steps(&mut running, 3);
    assert!(matches!(said(&agent), Some(ServiceState::Running { .. })));
    std::fs::write(server.data.path().join("services/svc_1/data/table"), "rows").unwrap();
    (server, agent, running)
}

fn containers(server: &Server) -> usize {
    server.runtime.processes().unwrap().len()
}

fn of_db(lines: &[TracedEvent], words: &str) -> usize {
    lines.iter().filter(|line| line.message().contains(words) && line.fields["service"] == DB).count()
}

#[test]
fn a_deleted_service_is_stopped_its_folder_removed_and_then_it_is_said_to_be_gone() {
    let (server, agent, mut running) = up("service-goes");
    let other = server.data.path().join("services/svc_10/data");
    std::fs::create_dir_all(&other).unwrap();
    hears(&agent, &is_deleted());
    let (goes_on, lines) = traced(|| running.step(Instant::now));
    assert!(!goes_on, "its thread is done");
    assert_eq!((containers(&server), server.has(""), server.named()), (0, false, None));
    assert_eq!(agent.apps.service_ports().of(DB), None, "its port is anyone's");
    assert_eq!(said(&agent), Some(ServiceState::Removed));
    assert_eq!(of_db(&lines, "is gone from this server"), 1);
    assert!(other.is_dir(), "another's is not touched");
}

/// `Restarts` after each step of it, and `ToldNothingItChangesNothing`.
#[test]
fn an_agent_that_stopped_after_any_step_of_it_has_the_next_one_do_the_rest_and_say_so() {
    for cut in ["told", "stopped", "half removed", "removed", "said"] {
        let (server, before, mut running) = up("service-goes-restarts");
        hears(&before, &is_deleted());
        let folder = server.data.path().join("services/svc_1");
        match cut {
            "told" => {}
            "stopped" => running.stopped().unwrap(),
            "half removed" => {
                running.stopped().unwrap();
                std::fs::remove_file(folder.join("data/table")).unwrap();
                std::fs::remove_file(folder.join("listened")).unwrap();
            }
            "removed" => running.stopped().and_then(|()| running.removed()).unwrap(),
            _ => assert!(!running.step(Instant::now)),
        }
        let left = (containers(&server), folder.exists());
        drop((before, running));

        let (agent, mut running) = server.agent();
        assert!(!running.step(Instant::now), "{cut}: told nothing yet");
        assert_eq!((containers(&server), folder.exists()), left, "{cut}: told nothing yet");
        hears(&agent, &is_deleted());
        assert_eq!(agent.to_put_away(&agent.services.told.last().unwrap()), [DB], "{cut}");
        assert!(!running.step(Instant::now), "{cut}");
        assert_eq!((containers(&server), folder.exists()), (0, false), "{cut}");
        assert_eq!(said(&agent), Some(ServiceState::Removed), "{cut}");
        assert_eq!(server.made(), 1, "{cut}");
    }
}

/// `must-fail-unnamed`, by the agent that ran it and by the next one, which finds it there.
#[test]
fn one_that_is_not_named_is_stopped_and_keeps_its_data_and_runs_on_that_once_it_is_named_again() {
    for restarts in [false, true] {
        let (server, mut agent, mut running) = up("service-unnamed");
        let port = server.named();
        if restarts {
            (agent, running) = server.agent();
        }
        for answer in [json!({}), json!({ "services": [told("svc_2", &json!({}))], "deleted": ["svc_3"] })] {
            hears(&agent, &answer);
            let (goes_on, lines) = traced(|| running.step(Instant::now));
            assert!(!goes_on);
            assert_eq!((containers(&server), server.named(), said(&agent)), (0, None, None), "{answer}");
            assert!(server.has("data/table") && server.has("listened"), "{answer}");
            assert_eq!(of_db(&lines, "is stopped, and keeps its data"), 1, "{answer}: {lines:?}");
            let left = agent.to_put_away(&agent.services.told.last().unwrap());
            assert!(!left.contains(&DB.to_owned()), "{answer}: said once, and not looked at again");
        }
        let mut running = Running::of(&agent, DB).unwrap();
        hears(&agent, &runs_db());
        steps(&mut running, 3);
        let is = said(&agent);
        assert!(matches!(is, Some(ServiceState::Running { .. })), "{is:?}");
        assert_eq!((server.made(), server.named()), (2, port));
        assert!(server.has("data/table"));
    }
}

/// `Starts` of an agent that is gone, which waited for the stop: once before the folder goes, and for one that is not
/// named after that was dealt with.
#[test]
fn a_start_that_comes_late_leaves_no_container() {
    let (server, agent, mut running) = up("service-goes-late");
    let (runtime, spec) = (Arc::downgrade(&server.runtime), server.runtime.spec(DB).unwrap());
    let came = AtomicBool::new(false);
    server.runtime.as_stopped(move |_| {
        if !came.swap(true, Ordering::SeqCst) {
            runtime.upgrade().unwrap().start(&spec).unwrap();
        }
    });
    hears(&agent, &json!({}));
    assert!(!running.step(Instant::now));
    assert_eq!(containers(&server), 1, "it came after the stop");
    assert_eq!(agent.to_put_away(&agent.services.told.last().unwrap()), [DB]);
    assert!(!running.step(Instant::now));
    assert_eq!(containers(&server), 0);

    let (server, agent, mut running) = up("service-goes-late-deleted");
    let (runtime, spec) = (Arc::downgrade(&server.runtime), server.runtime.spec(DB).unwrap());
    let came = AtomicBool::new(false);
    server.runtime.as_stopped(move |_| {
        if !came.swap(true, Ordering::SeqCst) {
            runtime.upgrade().unwrap().start(&spec).unwrap();
        }
    });
    hears(&agent, &is_deleted());
    assert!(!running.step(Instant::now));
    assert_eq!((server.made(), containers(&server), server.has("")), (2, 0, false));
}

/// Its thread judged on the answer before, which left it out.
#[test]
fn a_delete_heard_while_it_is_being_stopped_for_not_being_named_is_done_after_that() {
    let (server, agent, mut running) = up("service-goes-meanwhile");
    let (services, came) = (Arc::downgrade(&agent.services), AtomicBool::new(false));
    server.runtime.as_stopped(move |_| {
        if !came.swap(true, Ordering::SeqCst) {
            let services = services.upgrade().unwrap();
            services.told.heard("c".to_owned(), serde_json::from_value(is_deleted()).unwrap());
            services.put_away.told_again();
        }
    });
    hears(&agent, &json!({}));
    assert!(!running.step(Instant::now));
    assert!(server.has("data/table"), "it was stopped as one that is not named");
    assert_eq!(
        agent.to_put_away(&agent.services.told.last().unwrap()),
        [DB],
        "the delete is still to be done"
    );
    assert!(!running.step(Instant::now));
    assert_eq!((containers(&server), server.has(""), said(&agent)), (0, false, Some(ServiceState::Removed)));
    assert!(agent.to_put_away(&agent.services.told.last().unwrap()).is_empty(), "and done once");
}

#[test]
fn what_cannot_be_stopped_or_removed_is_tried_again_and_not_said_to_be_gone() {
    let (server, agent, mut running) = up("service-goes-stuck");
    hears(&agent, &is_deleted());
    let start = Instant::now();
    let mut looks =
        |from: u64, to: u64| traced(|| (from..to).all(|after| running.step(|| start + seconds(after)))).1;
    let is_gone = || said(&agent) == Some(ServiceState::Removed);

    server.runtime.cannot_stop(Some("the runtime service does not answer"));
    let lines = looks(0, 5);
    assert_eq!(of_db(&lines, "is still here"), 1, "said once: {lines:?}");
    assert!(server.has("data/table") && !is_gone(), "nothing goes while it may run");
    server.runtime.cannot_stop(None);

    // Where the folder for services is no folder, nothing in it can be removed.
    let (services, elsewhere) = (server.data.path().join("services"), server.data.path().join("elsewhere"));
    std::fs::rename(&services, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &services).unwrap();
    let lines = looks(100, 105);
    assert_eq!(of_db(&lines, "is still here"), 1, "said once: {lines:?}");
    assert!(!is_gone() && server.has("data/table"));

    std::fs::remove_file(&services).unwrap();
    std::fs::rename(&elsewhere, &services).unwrap();
    assert!(!running.step(|| start + seconds(300)));
    assert!(is_gone() && !server.has(""));
}

#[test]
fn a_backup_under_way_is_over_before_the_folder_of_a_deleted_service_goes() {
    let mut db = Backed::up("service-goes-backup");
    let (gates, dumps) = (Arc::clone(&db.gates), db.server.data.path().join("services/svc_1/dumps"));
    gates.shut("command");
    db.server.runtime.commands_end(move |_, words| {
        std::fs::write(dumps.join(words[1].rsplit('/').next().unwrap()), "rows").unwrap();
        gates.pass("command");
        ends(Some(0), "")
    });
    db.tells(Some(work("w1")));
    db.looks(1);
    db.soon(|db| db.dumps() == 1);
    hears(&db.agent, &is_deleted());
    assert!(db.running.step(Instant::now), "its command is not back yet");
    assert_eq!((containers(&db.server), db.server.has("data")), (0, true));
    db.gates.open("command");
    db.soon(|db| db.running.works.let_go());
    while db.running.step(Instant::now) {
        std::thread::sleep(Duration::from_millis(1));
    }
    db.agent.threads_beside().under_way().into_iter().for_each(|thread| thread.join().unwrap());
    assert!(!db.server.has(""), "nor does what is left of the backup make it again");
    assert_eq!(said(&db.agent), Some(ServiceState::Removed));
}

#[test]
fn a_dump_on_its_way_does_not_bring_the_folder_of_a_deleted_service_back() {
    let (server, agent, mut running) = up("service-goes-dump");
    let dump = Dump::of(&running.folder, "w1");
    assert!(dump.coming().is_ok() && server.has("sending"));
    hears(&agent, &is_deleted());
    assert!(!running.step(Instant::now));
    let refused = dump.coming().unwrap_err();
    assert!(refused.starts_with("cannot make a folder for the dump"), "{refused}");
    assert!(!server.has(""));
}

/// An agent beside `plane`, whose threads run, on a server with a table in its database's folder.
struct Beside {
    server: Server,
    plane: Arc<Plane>,
    agent: Agent,
    on: Arc<()>,
    start: Instant,
    after: u64,
}

impl Beside {
    fn up(name: &str) -> Self {
        let (server, (plane, url)) = (Server::new(name), plane(Some("a")));
        let agent = agent_of(&server.data, &url, ScriptedRunner::default(), Arc::clone(&server.runtime));
        let agent = agent.with_images(Images(Box::new(|_| Ok(()))));
        *plane.services.lock().unwrap() = (200, runs_db());
        let mut beside = Self { server, plane, agent, on: Arc::default(), start: Instant::now(), after: 0 };
        beside.until(|beside| beside.server.named().is_some());
        std::fs::write(beside.server.data.path().join("services/svc_1/data/table"), "rows").unwrap();
        beside
    }

    /// The table changes, and `answer` is what the control plane says from then on.
    fn answers(&mut self, to_run: &'static str, answer: (u16, Value)) {
        *self.plane.services.lock().unwrap() = answer;
        *self.plane.to_run.lock().unwrap() = Some(to_run);
        self.looks(1);
    }

    fn looks(&mut self, times: usize) {
        for _ in 0..times {
            self.after += 1;
            self.agent.refresh_routes(false).unwrap();
            self.agent.tend_services(|| self.start + seconds(self.after));
            self.agent.run_services(&self.on);
        }
    }

    /// A step of the database's thread at once, in place of a second from now: it goes on.
    #[track_caller]
    fn steps_on(&self) {
        assert!(Running::of(&self.agent, DB).unwrap().step(Instant::now));
    }

    fn until(&mut self, seen: impl Fn(&Self) -> bool) {
        let limit = Limit::of(Duration::from_secs(20));
        while !seen(self) {
            assert!(!limit.is_over(), "{:?}", self.plane.sent(SAYS));
            self.looks(1);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// How often `id` was said to be gone.
    fn gone(&self, id: &str) -> usize {
        let words =
            self.plane.sent(SAYS).into_iter().flat_map(|sent| sent["services"].as_array().unwrap().clone());
        words.filter(|word| word["id"] == id && word["state"]["is"] == "removed").count()
    }
}

#[test]
fn an_answer_that_is_empty_unreadable_or_an_error_or_none_at_all_removes_nothing() {
    let mut beside = Beside::up("service-stays-answers");
    let away = json!({ "code": "unavailable", "message": "away" });
    let unreadable = [json!({ "deleted": DB }), json!([DB]), json!({ "deleted": [DB], "services": 7 })];
    let unreadable = unreadable.into_iter().map(|answer| (200, answer));
    for (to_run, answer) in ["b", "c", "d", "e"].into_iter().zip(unreadable.chain([(503, away)])) {
        beside.answers(to_run, answer.clone());
        beside.steps_on();
        assert_eq!((containers(&beside.server), beside.server.named().is_some()), (1, true), "{answer:?}");
        assert!(beside.server.has("data/table"), "{answer:?}");
    }
    beside.answers("f", (200, json!({})));
    beside.until(|beside| {
        containers(&beside.server) == 0 && beside.agent.services.put_away.held().contains_key(DB)
    });
    beside.looks(3);
    assert!(beside.server.has("data/table"), "one that names nothing stops it, and no more");
    assert_eq!(beside.gone(DB), 0);
}

#[test]
fn one_named_both_as_one_to_run_and_as_deleted_runs_on_and_the_log_says_so_once() {
    let mut beside = Beside::up("service-stays-both");
    let mut both = runs_db();
    both["deleted"] = json!([DB]);
    let ((), lines) = traced(|| {
        beside.answers("b", (200, both));
        beside.steps_on();
        beside.looks(5);
    });
    assert_eq!(of_db(&lines, "named both"), 1, "{lines:?}");
    assert_eq!((containers(&beside.server), beside.server.made()), (1, 1));
    assert!(beside.server.has("data/table") && beside.gone(DB) == 0);
}

/// Without this the control plane, which names it until it hears that, would never forget it.
#[test]
fn one_of_which_nothing_is_here_is_said_to_be_gone_each_time_it_is_named() {
    let mut beside = Beside::up("service-gone-again");
    let deleted = json!({ "deleted": [DB, "svc_7"] });
    beside.answers("b", (200, deleted.clone()));
    beside.until(|beside| beside.gone(DB) == 1 && beside.gone("svc_7") == 1);
    beside.looks(5);
    assert_eq!((beside.gone(DB), beside.gone("svc_7")), (1, 1), "once for each answer");
    // The control plane did not take in what it was told.
    *beside.plane.takes.lock().unwrap() = 503;
    beside.answers("c", (200, deleted));
    beside.until(|beside| beside.gone(DB) >= 3 && beside.gone("svc_7") >= 3);
    *beside.plane.takes.lock().unwrap() = 200;
    beside.looks(100);
    let said = beside.gone(DB);
    beside.looks(100);
    assert_eq!(beside.gone(DB), said, "until it was taken");
    assert!(!beside.server.has(""));
}
