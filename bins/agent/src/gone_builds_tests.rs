use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde_json::{Value, json};
use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_ports::{ProcessSpec, Runtime};
use weft_testkit::{TempDir, traced};

use super::*;
use crate::claimed::beside_a_job::{assigned, soon};
use crate::claimed::tests::answering;
use crate::tests::calling;

const MINUTE: Duration = Duration::from_secs(60);

/// A server whose routing table names prj_1/rev_1, and a control plane that says which builds are gone.
struct Server {
    data: TempDir,
    agent: Agent,
    runtime: Arc<MemoryRuntime>,
    clock: Arc<ManualClock>,
    /// The builds it was asked about, one entry a question.
    asked: Arc<Mutex<Vec<Vec<String>>>>,
    /// What it answers with: 200 names every build whose revision begins with `rev_gone`.
    status: Arc<AtomicU16>,
}

impl Server {
    fn new(name: &str) -> Self {
        let (data, runtime) = (TempDir::new(name), Arc::new(MemoryRuntime::default()));
        let (asked, status) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicU16::new(200)));
        let (heard, answers) = (Arc::clone(&asked), Arc::clone(&status));
        let control_plane = answering(move |first, body| {
            if !first.starts_with("POST /v1/agent/builds/gone ") {
                return (503, "down".to_owned());
            }
            let body: Value = serde_json::from_str(body).unwrap();
            assert_eq!(body["server"], "srv_1");
            let builds = body["builds"].as_array().unwrap().clone();
            let key =
                |b: &Value| format!("{}/{}", b["project"].as_str().unwrap(), b["revision"].as_str().unwrap());
            heard.lock().unwrap().push(builds.iter().map(key).collect());
            let gone = |b: &&Value| b["revision"].as_str().unwrap().starts_with("rev_gone");
            let mut gone: Vec<Value> = builds.iter().filter(gone).cloned().collect();
            // Whatever it was asked about, it names one the server serves, and one from the end of a long list.
            gone.extend(
                ["rev_1", "rev_last"].map(|revision| json!({"project": "prj_1", "revision": revision})),
            );
            match answers.load(Ordering::SeqCst) {
                200 => (200, json!({ "gone": gone }).to_string()),
                404 => (404, json!({"code": "not_found", "message": "no operation at it"}).to_string()),
                status => (status, "down".to_owned()),
            }
        });
        let clock = Arc::new(ManualClock::at(1_000));
        let agent = calling(&data, Arc::clone(&runtime), &control_plane).with_clock(Arc::clone(&clock));
        Self { data, agent, runtime, clock, asked, status }
    }

    fn builds(&self) -> PathBuf {
        self.data.path().join("builds/prj_1")
    }

    /// Keeps a build of `revision` here, with all that is kept beside one.
    fn holds(&self, revision: &str) {
        let builds = self.builds();
        std::fs::create_dir_all(builds.join(revision)).unwrap();
        std::fs::write(builds.join(revision).join("index.html"), "hello").unwrap();
        for beside in ["deploy.json", "env.json", "build.log", "route-env.json", "vercel.json", "kept"] {
            std::fs::write(builds.join(format!("{revision}.{beside}")), "{}").unwrap();
        }
        let snapshots = self.data.path().join("snapshots");
        std::fs::create_dir_all(snapshots.join(format!("prj_1.{revision}.web"))).unwrap();
        std::fs::write(snapshots.join(format!("prj_1.{revision}.web.json")), r#"{"port":1}"#).unwrap();
        let keeping = self.data.path().join("keeping/prj_1");
        std::fs::create_dir_all(&keeping).unwrap();
        std::fs::write(keeping.join(format!("{revision}.json")), "{}").unwrap();
    }

    /// What is on this server's disk of `revision`, wherever it is.
    fn left_of(&self, revision: &str) -> Vec<String> {
        let mut left: Vec<String> = ["builds/prj_1", "snapshots", "keeping/prj_1"]
            .iter()
            .flat_map(|folder| names(&self.data.path().join(folder)))
            .filter(|name| name.split('.').any(|part| part == revision))
            .collect();
        left.sort();
        left
    }

    fn looks(&self) {
        self.agent.delete_gone_builds();
    }

    /// What it asked about since this was last called.
    fn asked(&self) -> Vec<Vec<String>> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }
}

fn names(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|entry| entry.file_name().into_string().unwrap()).collect()
}

fn runs(server: &Server, id: &str) {
    let process = ProcessSpec {
        id: id.to_owned(),
        command: "serve".to_owned(),
        build: "/builds".into(),
        dir: "/builds".into(),
        env: Vec::new(),
        limits: weft_domain::AppLimits::for_environment(weft_domain::EnvTarget::Preview),
        image: None,
        toolchain: Vec::new(),
        calls: None,
    };
    server.runtime.start(&process).unwrap();
}

#[test]
fn deletes_a_build_that_is_gone_with_all_that_was_kept_beside_it_and_no_other() {
    let server = Server::new("gone-deletes");
    // Its name begins as the other's does.
    for revision in ["rev_gone", "rev_go", "rev_kept"] {
        server.holds(revision);
    }
    let kept = server.left_of("rev_kept");
    assert_eq!(kept.len(), 10, "{kept:?}");
    server.looks();
    assert_eq!(server.asked(), [["prj_1/rev_go", "prj_1/rev_gone", "prj_1/rev_kept"]], "not the routed one");
    assert_eq!(server.left_of("rev_gone"), [""; 0]);
    assert_eq!(server.left_of("rev_kept"), kept, "the control plane did not name it");
    assert_eq!(server.left_of("rev_go").len(), 10);
    assert_eq!(server.left_of("rev_1").len(), 2, "named, though nobody asked about it");
}

/// The table on disk is the one the server serves: a build that stands in for one not built yet is in it, whatever the
/// control plane routes (`unbuilt`; "as-routed" in `specs/tla/PreviewRemovalServer.tla`).
#[test]
fn asks_nothing_about_a_build_it_serves_in_place_of_another() {
    let server = Server::new("gone-stands-in");
    server.holds("rev_gone1");
    let serves = |revision: &str| {
        let route = json!({"host": "shop.weft.test", "project": "prj_1", "revision": revision,
                           "environment": "production"});
        json!({ "routes": [route] })
    };
    std::fs::write(server.data.path().join("routes.json"), serves("rev_gone1").to_string()).unwrap();
    let routed = serde_json::from_value(serves("rev_new")).unwrap();
    let table = server.agent.take_routes(&routed, false);
    std::fs::write(server.data.path().join("routes.json"), json!(table).to_string()).unwrap();
    server.looks();
    assert_eq!(server.asked(), [["prj_1/rev_1"]]);
    assert_eq!(server.left_of("rev_gone1").len(), 10);
}

#[test]
fn asks_nothing_about_a_build_that_runs_or_that_a_job_makes() {
    let server = Server::new("gone-in-use");
    for revision in ["rev_gone1", "rev_gone2"] {
        server.holds(revision);
    }
    runs(&server, "prj_1.rev_gone1.web");
    server.agent.apps.building("prj_1/rev_gone2".to_owned());
    server.looks();
    assert_eq!(server.asked(), [[""; 0]; 0], "there is nothing to ask about");
    assert_eq!((server.left_of("rev_gone1").len(), server.left_of("rev_gone2").len()), (10, 10));
}

/// "trusting": what it was told is gone may be in use by the time it is deleted.
#[test]
fn leaves_alone_what_is_in_use_since_it_asked() {
    let server = Server::new("gone-since");
    server.holds("rev_gone");
    let started = server.agent.etag.lock().unwrap();
    server.looks();
    drop(started);
    assert_eq!(server.asked().len(), 1);
    server.agent.apps.building("prj_1/rev_gone".to_owned());
    server.looks();
    assert_eq!(server.left_of("rev_gone").len(), 10, "a job makes it");
    server.agent.apps.keep_routed(true);
    server.clock.advance(10 * MINUTE);
    server.looks();
    assert_eq!(server.asked().len(), 1, "asked about again");
    assert_eq!(server.left_of("rev_gone"), [""; 0]);
}

/// "beside-a-table": and beside a freeze, a wake or a start, and an upload to the bucket. What it was told holds: once
/// the way is free it deletes without asking again.
#[test]
fn waits_while_a_table_is_fetched_an_app_started_a_build_sent_or_a_log_not_sent_yet() {
    let server = Server::new("gone-waits");
    server.holds("rev_gone");
    let (agent, whole) = (&server.agent, server.left_of("rev_gone").len());
    let table = agent.etag.lock().unwrap();
    server.looks();
    assert_eq!(server.left_of("rev_gone").len(), whole, "a table is fetched");
    drop(table);
    let turn = agent.apps.turn_if_free().unwrap();
    server.looks();
    assert_eq!(server.left_of("rev_gone").len(), whole, "an app is started or stopped");
    drop(turn);
    let sending = agent.keeping.one.lock().unwrap();
    server.looks();
    assert_eq!(server.left_of("rev_gone").len(), whole, "a build is sent to the bucket");
    drop(sending);
    let (log, env) = (server.data.path().join("runs/run_1.log"), std::collections::BTreeMap::new());
    agent.apps.build_logs.start_as(&log, "prj_1", "rev_gone", "run:run_1", &env).unwrap();
    server.looks();
    assert_eq!(server.left_of("rev_gone").len(), whole, "a command runs in a copy of it");
    agent.apps.build_logs.forget(&["run:run_1".to_owned()]);
    server.looks();
    assert_eq!(server.left_of("rev_gone"), [""; 0]);
    assert_eq!(server.asked().len(), 1, "asked once");
}

/// Whether `so` holds for a tenth of a second: what waits for a turn that is not given never makes it untrue.
fn stays(so: impl Fn() -> bool) -> bool {
    let since = Instant::now();
    while so() && since.elapsed() < Duration::from_millis(100) {
        std::thread::yield_now();
    }
    so()
}

/// "beside-a-job": a job that begins says what it makes in a turn of its own, and the deletion after it sees that.
#[test]
fn deletes_nothing_in_the_turn_a_job_begins_in() {
    let server = Server::new("gone-after-a-job");
    server.holds("rev_gone");
    let table = server.agent.etag.lock().unwrap();
    server.looks();
    drop(table);
    let begins = server.agent.deletion_turn();
    std::thread::scope(|scope| {
        let looks = scope.spawn(|| server.looks());
        assert!(stays(|| !looks.is_finished()), "it did not wait for its turn");
        server.agent.apps.building("prj_1/rev_gone".to_owned());
        drop(begins);
    });
    assert_eq!((server.asked().len(), server.left_of("rev_gone").len()), (1, 10));
}

/// And the other way around: a job begins once the build under deletion is gone whole.
#[test]
fn no_job_begins_a_build_while_one_is_deleted() {
    let server = Server::new("gone-before-a-job");
    let job = serde_json::from_value(assigned("rev_new")).unwrap();
    let deletes = server.agent.deletion_turn();
    std::thread::scope(|scope| {
        scope.spawn(|| drop(server.agent.do_claimed(&job)));
        assert!(stays(|| server.agent.apps.being_built().is_none()), "it did not wait for its turn");
        drop(deletes);
        soon("the job never began", || server.agent.apps.builds("prj_1/rev_new"));
    });
}

#[test]
fn asks_every_ten_minutes_and_nothing_when_there_is_nothing_to_ask_about() {
    let server = Server::new("gone-often");
    server.looks();
    assert_eq!(server.asked(), [[""; 0]; 0], "it holds what it serves alone");
    server.holds("rev_kept");
    server.clock.advance(10 * MINUTE - Duration::from_millis(1));
    server.looks();
    assert_eq!(server.asked(), [[""; 0]; 0], "looked less than ten minutes ago");
    for _ in 0..3 {
        server.clock.advance(10 * MINUTE);
        server.looks();
        server.looks();
        assert_eq!(server.asked(), [["prj_1/rev_kept"]]);
    }
}

#[test]
fn goes_on_where_it_stopped_when_it_holds_more_than_a_hundred() {
    let server = Server::new("gone-many");
    let kept: Vec<String> = (100..330).map(|n| format!("rev_{n}")).collect();
    for revision in &kept {
        std::fs::write(server.builds().join(format!("{revision}.deploy.json")), "{}").unwrap();
    }
    server.holds("rev_gone");
    server.holds("rev_last");
    server.looks();
    assert_eq!(server.left_of("rev_last").len(), 10, "named, though it was not asked about yet");
    for _ in 0..5 {
        server.looks();
    }
    let asked = server.asked();
    assert_eq!(asked.iter().map(Vec::len).collect::<Vec<_>>(), [100, 100, 32]);
    let all: Vec<String> = kept
        .iter()
        .map(String::as_str)
        .chain(["rev_gone", "rev_last"])
        .map(|r| format!("prj_1/{r}"))
        .collect();
    assert_eq!(asked.concat(), all, "each once");
    assert_eq!((server.left_of("rev_gone"), server.left_of("rev_last")), (Vec::new(), Vec::new()));
    server.clock.advance(10 * MINUTE);
    server.looks();
    assert_eq!(server.asked()[0][0], "prj_1/rev_100", "from the first one again");
}

/// "whole-only": the agent stopped half way, and its folder or a file beside it is left.
#[test]
fn finds_what_is_left_of_a_build_whose_deletion_was_cut_short() {
    let server = Server::new("gone-half");
    for revision in ["rev_gone1", "rev_gone2"] {
        server.holds(revision);
        std::fs::remove_file(server.builds().join(format!("{revision}.deploy.json"))).unwrap();
    }
    std::fs::remove_dir_all(server.builds().join("rev_gone2")).unwrap();
    server.looks();
    assert_eq!((server.left_of("rev_gone1"), server.left_of("rev_gone2")), (Vec::new(), Vec::new()));
}

#[test]
fn deletes_nothing_without_an_answer_and_asks_again_in_a_minute() {
    let server = Server::new("gone-down");
    server.holds("rev_gone");
    server.status.store(503, Ordering::SeqCst);
    let ((), said) = traced(|| server.looks());
    assert_eq!(said.iter().map(|said| said.level.as_str()).collect::<Vec<_>>(), ["WARN"]);
    server.looks();
    assert_eq!((server.asked().len(), server.left_of("rev_gone").len()), (1, 10));
    server.status.store(200, Ordering::SeqCst);
    server.clock.advance(MINUTE);
    server.looks();
    assert_eq!((server.asked().len(), server.left_of("rev_gone").len()), (1, 0));
}

#[test]
fn deletes_nothing_while_the_runtime_cannot_say_what_runs() {
    let server = Server::new("gone-unlisted");
    server.holds("rev_gone");
    server.runtime.cannot_list(Some("cannot allocate memory"));
    server.looks();
    assert_eq!((server.asked().len(), server.left_of("rev_gone").len()), (0, 10));
    server.runtime.cannot_list(None);
    server.looks();
    assert_eq!((server.asked().len(), server.left_of("rev_gone").len()), (1, 0));
}

/// A control plane of an earlier release has no such route: that is no fault, and is not asked again each minute.
#[test]
fn says_nothing_of_a_control_plane_that_does_not_know_the_question() {
    let server = Server::new("gone-earlier");
    server.holds("rev_gone");
    server.status.store(404, Ordering::SeqCst);
    let ((), said) = traced(|| {
        server.looks();
        server.clock.advance(9 * MINUTE);
        server.looks();
    });
    assert!(said.is_empty(), "{said:?}");
    assert_eq!((server.asked().len(), server.left_of("rev_gone").len()), (1, 10));
    server.clock.advance(MINUTE);
    server.looks();
    assert_eq!(server.asked().len(), 1, "it may be of a later release by now");
}
