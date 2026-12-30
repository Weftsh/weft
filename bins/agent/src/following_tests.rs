//! The routing table is read every two seconds while no claim is held with it, whatever the agent does meanwhile
//! (`specs/tla/HeldClaim.tla`, `SyncWhileGoingOver`), against a control plane that holds claims as the real one does.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use weft_adapter_fakes::{MemoryRuntime, ScriptedRunner};
use weft_domain::{ConfigKind, DeploySpec, Service, ServiceKind};
use weft_ports::Runtime;
use weft_testkit::{TempDir, time_that_ran::Limit, traced};

use super::{FOLLOWED_EVERY, Known, LOOKED_AT_EVERY, OTHERS_FIRST, Reader};
use crate::claimed::beside_a_job::{SOON, build, routed, routing, running, soon, stays};
use crate::claimed::tests::{agent_waiting, answering_tagged};
use crate::held::every;
use crate::{Agent, Turn};

pub(crate) const SLOW_WEB: &str = "prj_slow.rev_1.web";

/// The control plane: the table it has now, and the calls it was asked.
#[derive(Default)]
pub(crate) struct Plane {
    table: Mutex<Value>,
    pub(crate) down: AtomicBool,
    /// Holds no claim any longer.
    closing: AtomicBool,
    /// `read`, `claim`, and `runs <revisions>` for what the apps are said to be doing, in order, beside what a test adds.
    calls: Mutex<Vec<String>>,
    /// Answers every claim held this long with nothing, where it is set.
    hold: Option<Duration>,
}

fn tag(table: &str) -> String {
    format!("\"{:x}\"", table.bytes().fold(7_u64, |sum, b| sum.wrapping_mul(31) + u64::from(b)))
}

impl Plane {
    pub(crate) fn routes(&self, table: Value) {
        *self.table.lock().unwrap() = table;
    }

    fn answer(&self, first: &str, sent: &str) -> (u16, String) {
        let sent: Value = serde_json::from_str(sent).unwrap_or_default();
        let call = |said: String| self.calls.lock().unwrap().push(said);
        let table = || self.table.lock().unwrap().to_string();
        if first.contains("/agent/routes?") {
            call("read".to_owned());
            return (if self.down.load(Ordering::SeqCst) { 503 } else { 200 }, table());
        }
        if first.contains(weft_contracts::APPS_ROUTE.1) {
            let apps = sent["apps"].as_array().into_iter().flatten();
            let revisions: Vec<&str> = apps.filter_map(|app| app["revision"].as_str()).collect();
            call(format!("runs {}", revisions.join(" ")));
        }
        if first.contains("/agent/claim ") {
            call(format!("claim {}", sent["routes"].as_str().unwrap_or("untagged")));
            let asked = Instant::now();
            while sent["wait_seconds"].is_u64()
                && !self.closing.load(Ordering::SeqCst)
                // ast-grep-ignore: test-limit-counts-a-halt (a real time: how long a claim is held)
                && self.hold.is_none_or(|hold| asked.elapsed() < hold)
            {
                if sent["routes"] != tag(&table()) {
                    return (200, json!({"changed": true}).to_string());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        (200, "{}".to_owned())
    }

    fn count(&self, what: &str) -> usize {
        self.calls.lock().unwrap().iter().filter(|call| call.starts_with(what)).count()
    }
}

pub(crate) struct Server {
    pub(crate) data: TempDir,
    pub(crate) runtime: Arc<MemoryRuntime>,
    pub(crate) plane: Arc<Plane>,
    pub(crate) agent: Arc<Agent>,
}

impl Server {
    /// One whose web apps listen at once, for a control plane that says `table`. It waits for one that does not for far
    /// longer than any test takes.
    pub(crate) fn new(name: &str, table: Value, plane: Plane) -> Self {
        let (data, runtime) = (TempDir::new(name), Arc::new(MemoryRuntime::default()));
        runtime.all_listen_but(&[]);
        for revision in ["rev_1", "rev_2", "rev_3", "rev_4"] {
            build(&data, revision);
        }
        build_web(&data, "prj_slow", "rev_1");
        plane.routes(table);
        let plane = Arc::new(plane);
        let answers = Arc::clone(&plane);
        let url = answering_tagged(move |first, sent| answers.answer(first, sent), |body| Some(tag(body)));
        let minute = Duration::from_secs(60);
        let agent = agent_waiting(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime), minute);
        Self { data, runtime, plane, agent: Arc::new(agent) }
    }

    /// The agent's own loops beside `meanwhile`, stopped once that is over, however it ends.
    pub(crate) fn runs(&self, meanwhile: impl FnOnce()) {
        struct Ends<'a>(&'a Server, &'a AtomicBool);
        impl Drop for Ends<'_> {
            fn drop(&mut self) {
                self.1.store(true, Ordering::SeqCst);
                self.0.plane.closing.store(true, Ordering::SeqCst);
                self.0.runtime.all_listen_but(&[]);
            }
        }
        let stop = &AtomicBool::new(false);
        std::thread::scope(|scope| {
            let _ends = Ends(self, stop);
            scope.spawn(|| self.agent.run_until(stop));
            meanwhile();
        });
    }

    /// Whether the slow app was started and does not listen yet, so the router is not told of it.
    pub(crate) fn waits(&self) -> bool {
        let told = std::fs::read_to_string(self.data.path().join("upstreams.json")).unwrap_or_default();
        self.runtime.processes().unwrap().iter().any(|(id, status)| {
            id == SLOW_WEB && *status == weft_ports::ProcessStatus::Running && !told.contains("prj_slow")
        })
    }

    /// Reads the table as the loop beside all else does.
    pub(crate) fn read_beside(&self) {
        let _taking = self.agent.table.take();
        self.agent.fetch(Reader::Beside).unwrap();
    }

    /// As if the last read had been `ago`.
    fn last_read(&self, ago: Duration) {
        self.agent.table.seen().at = Instant::now().checked_sub(ago);
    }
}

/// Keeps a build of `project`'s `revision` in `data` that runs one web process.
pub(crate) fn build_web(data: &TempDir, project: &str, revision: &str) {
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    let (name, command) = ("web".to_owned(), "node server.js".to_owned());
    spec.services.push(Service { name, command, kind: ServiceKind::Web });
    let builds = data.path().join("builds").join(project);
    std::fs::create_dir_all(builds.join(revision)).unwrap();
    std::fs::write(builds.join(format!("{revision}.deploy.json")), serde_json::to_vec(&spec).unwrap())
        .unwrap();
}

/// Production of prj_1 at `revision`, and the slow app.
pub(crate) fn with_slow(revision: &str) -> Value {
    let mut table = routing(revision, None);
    table["routes"].as_array_mut().unwrap().push(json!({"host": "slow.weft.test", "project": "prj_slow",
        "revision": "rev_1", "environment": "production"}));
    table
}

/// The revision production of prj_1 is served with.
pub(crate) fn serves(agent: &Agent, revision: &str) -> bool {
    agent.last_routes().is_some_and(|table| {
        table.routes.iter().any(|route| route.project == "prj_1" && route.revision == revision)
    })
}

/// `HeldClaimMC.must-fail-waits.cfg`, with the app started in the claim loop's own turn. What the read brings runs
/// before the next claim, and is reported beside it (`sending`).
#[test]
fn a_change_reaches_the_router_and_runs_while_an_app_started_by_the_claim_loop_does_not_listen() {
    let server = Server::new("agent-follows-claims", with_slow("rev_1"), Plane::default());
    server.runtime.all_listen_but(&[SLOW_WEB]);
    let plane = Arc::clone(&server.plane);
    server.runtime.as_started(move |id| plane.calls.lock().unwrap().push(format!("starts {id}")));
    server.runs(|| {
        soon("the slow app was never started", || server.waits());
        server.plane.routes(with_slow("rev_2"));
        soon("the change waited for the app to listen", || serves(&server.agent, "rev_2"));
        assert!(server.waits(), "the app was not waited for any more");
        assert_eq!(server.plane.count("claim"), 0, "claimed before the apps were gone over");
        assert!(!running(&*server.runtime).contains(&"rev_2".to_owned()), "its turn comes after");

        server.runtime.all_listen_but(&[]);
        soon("no claim was made once the app listened", || server.plane.count("claim") == 1);
        let calls = server.plane.calls.lock().unwrap().clone();
        let started = calls.iter().position(|call| call == "starts prj_1.rev_2.worker");
        let claimed = calls.iter().position(|call| call.starts_with("claim"));
        assert!(started.is_some() && started < claimed, "it did not run before the claim: {calls:?}");
        assert!(running(&*server.runtime).contains(&"rev_2".to_owned()));
        assert_eq!(calls[claimed.unwrap()], format!("claim {}", tag(&with_slow("rev_2").to_string())));
        soon("it was never reported", || server.plane.count("runs rev_2 rev_1") > 0);
    });
}

/// The same with the app started by the loop that keeps house, whose turn the claim loop's waits for.
#[test]
fn a_change_reaches_the_router_while_an_app_started_by_the_house_keeping_does_not_listen() {
    let server = Server::new("agent-follows-house", with_slow("rev_1"), Plane::default());
    server.runs(|| {
        soon("no claim was held", || server.plane.count("claim") == 1);
        server.runtime.all_listen_but(&[SLOW_WEB]);
        server.runtime.exit(SLOW_WEB, Some(1), "it crashed");
        soon("the app was never started again", || server.waits());
        // The claim is answered, and the turn after it waits for the house-keeping.
        server.plane.routes(with_slow("rev_2"));
        soon("the claim was not answered", || serves(&server.agent, "rev_2"));
        server.plane.routes(with_slow("rev_3"));
        soon("the change waited for the app to listen", || serves(&server.agent, "rev_3"));
        assert!(server.waits(), "the app was not waited for any more");
        assert_eq!(server.plane.count("claim"), 1, "the claim loop did not wait for the house-keeping");
    });
}

/// The same where the agent's first read fails, as when it starts before the control plane can be reached: the claim loop
/// then starts the apps of the last table, and reads again only once they listen.
#[test]
fn a_change_reaches_the_router_after_a_first_read_that_failed_while_an_app_does_not_listen() {
    let server = Server::new("agent-follows-first", with_slow("rev_1"), Plane::default());
    let last = with_slow("rev_1").to_string();
    std::fs::write(server.data.path().join("routes.json"), last).unwrap();
    server.runtime.all_listen_but(&[SLOW_WEB]);
    server.plane.down.store(true, Ordering::SeqCst);
    server.runs(|| {
        soon("the slow app was never started", || server.waits());
        soon("the first read did not fail", || server.agent.table.seen().failed);
        server.plane.routes(with_slow("rev_2"));
        server.plane.down.store(false, Ordering::SeqCst);
        soon("the change waited for the app to listen", || serves(&server.agent, "rev_2"));
        assert!(server.waits(), "the app was not waited for any more");
    });
}

#[test]
fn an_idle_server_reads_nothing_while_its_claims_are_held() {
    let plane = Plane { hold: Some(FOLLOWED_EVERY + Duration::from_millis(400)), ..Plane::default() };
    let server = Server::new("agent-follows-idle", routing("rev_1", None), plane);
    // These two loops alone: the crons read a table of their own each minute.
    let (agent, stop) = (&server.agent, &AtomicBool::new(false));
    std::thread::scope(|scope| {
        scope.spawn(|| agent.run_jobs_until(stop));
        scope.spawn(|| every(LOOKED_AT_EVERY, stop, || agent.read_if_due()));
        let limit = Limit::of(SOON * 4);
        while server.plane.count("claim") < 3 && !limit.is_over() {
            std::thread::sleep(Duration::from_millis(5));
        }
        stop.store(true, Ordering::SeqCst);
        server.plane.closing.store(true, Ordering::SeqCst);
    });
    assert!(server.plane.count("claim") >= 3, "its claims were not made");
    assert_eq!(server.plane.count("read"), 1, "{:?}", server.plane.calls.lock().unwrap());
}

/// With each look `LOOKED_AT_EVERY` after the one before, a read begins 2.5 seconds after the one before it ended, at
/// the latest.
#[test]
fn two_seconds_with_no_claim_held_are_the_longest_without_a_read() {
    assert!(FOLLOWED_EVERY + OTHERS_FIRST + LOOKED_AT_EVERY <= Duration::from_millis(2500));
    let (table, poll) = (Known::default(), Duration::from_secs(5));
    // One time for all of it: a read that ends later than this ended no time ago.
    let now = Instant::now();
    let due = || table.due(poll, now);
    let ago = |ago: Duration| table.seen().at = now.checked_sub(ago);
    assert!(!due(), "the claim loop has not tried yet");
    table.read(Reader::Turn, None);
    assert!(table.seen().at.is_some(), "after a first read that fails none would be due");
    table.read(Reader::Turn, Some(Some("one".to_owned())));
    assert!(!due());
    ago(FOLLOWED_EVERY);
    assert!(due());

    // Beside a job another thread reads as often: that one comes first.
    table.job_begins();
    assert!(!due());
    ago(FOLLOWED_EVERY + OTHERS_FIRST);
    assert!(due(), "that one is held up");
    table.read(Reader::Turn, Some(Some("one".to_owned())));

    // A claim held with the table on disk hears of any other; one with an older table says nothing of this one.
    ago(FOLLOWED_EVERY);
    let holds = |tag: &str| (20, tag.to_owned());
    assert!(!table.claimed_with(Some(&holds("one")), due));
    assert!(!due(), "it was compared until the claim ended");
    ago(FOLLOWED_EVERY);
    assert!(table.claimed_with(None, due), "not compared, as while a move waits on this server");
    table.read(Reader::Beside, Some(Some("two".to_owned())));
    ago(FOLLOWED_EVERY);
    assert!(table.claimed_with(Some(&holds("one")), due));
    assert!(due(), "the end of such a claim says nothing either");

    // A control plane that is out of reach is asked as often as the agent polls, after the claim loop.
    table.read(Reader::Beside, None);
    ago(poll);
    assert!(!due());
    ago(poll + OTHERS_FIRST);
    assert!(due());
}

#[test]
fn a_read_that_fails_leaves_the_last_table_and_is_said_once_until_one_works() {
    let server = Server::new("agent-follows-down", routing("rev_1", None), Plane::default());
    server.agent.sync().unwrap();
    let failing = |down: bool| server.plane.down.store(down, Ordering::SeqCst);
    let ((), said) = traced(|| {
        for (down, revision) in [(true, "rev_1"), (true, "rev_1"), (false, "rev_2"), (true, "rev_2")] {
            failing(down);
            server.plane.routes(routing(if down { "rev_3" } else { "rev_2" }, None));
            server.last_read(SOON);
            server.agent.read_if_due();
            assert!(routed(&server.agent, revision));
            // Not due again at once, whether or not it failed.
            let reads = server.plane.count("read");
            server.agent.read_if_due();
            assert_eq!(server.plane.count("read"), reads);
        }
    });
    let said = said.iter().filter(|event| event.message() == "the routing table was not read, trying again");
    assert_eq!(said.count(), 2);
}

/// The table names a revision that a job builds again here, as after a rollback to one whose build was removed.
#[test]
fn a_revision_being_built_is_routed_by_no_read_before_its_build_is_done_and_reported() {
    let server = Server::new("agent-follows-build", routing("rev_1", None), Plane::default());
    server.agent.sync().unwrap();
    server.agent.table.job_begins();
    server.agent.apps.building("prj_1/rev_2".to_owned());
    server.plane.routes(routing("rev_2", None));
    server.read_beside();
    assert!(routed(&server.agent, "rev_1"), "sent to a revision that is not up yet");

    // Reported, and the table read after it: from then on it is served, before the apps were gone over too.
    server.agent.refresh_routes(false).unwrap();
    assert!(routed(&server.agent, "rev_2"));
    server.read_beside();
    assert!(routed(&server.agent, "rev_2"), "sent back to what it replaced");
}

/// The control plane has a new table at every read, and one is read each time the apps are gone over.
#[test]
fn a_table_that_moves_on_and_on_keeps_no_claim_from_being_made() {
    let server = Arc::new(Server::new("agent-follows-moving", routing("rev_1", None), Plane::default()));
    let (reads, next) = (Arc::downgrade(&server), AtomicBool::new(false));
    let moves_on = move |_: &str| {
        let Some(server) = reads.upgrade() else { return };
        let revision = if next.fetch_xor(true, Ordering::SeqCst) { "rev_3" } else { "rev_2" };
        server.plane.routes(routing(revision, None));
        server.read_beside();
    };
    server.runtime.as_started(moves_on);
    let turn = server.agent.turn(Some(20), &mut || {}).unwrap();
    assert!(matches!(turn, Turn::Changed), "what moved since is the claim's answer");
    let calls = server.plane.calls.lock().unwrap().clone();
    let claim = format!("claim {}", tag(&routing("rev_2", None).to_string()));
    assert_eq!(calls, ["read", "read", "read", &claim], "gone over twice, and claimed with the second one");
    assert_eq!(running(&*server.runtime), ["rev_2"]);
}

/// `TableTagMC.must-fail-looks.cfg`: the claim loop looks while the loop beside all else has the new table on disk and
/// has not noted its `ETag` yet, held there by the edge's addresses, a pipe it reads in between.
#[test]
fn a_table_that_is_being_written_is_gone_over_before_the_claim() {
    let server = Server::new("agent-follows-written", routing("rev_1", None), Plane::default());
    server.agent.sync().unwrap();
    let addresses = server.data.path().join("edge/addresses");
    std::fs::remove_file(&addresses).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(&addresses).status().unwrap().success());
    let held = std::fs::File::options().read(true).write(true).open(&addresses).unwrap();
    server.plane.routes(routing("rev_2", None));
    std::thread::scope(|scope| {
        scope.spawn(|| server.read_beside());
        soon("the new table was never written", || routed(&server.agent, "rev_2"));
        let looks = scope.spawn(|| server.agent.go_over_what_moved().unwrap());
        stays(|| !looks.is_finished());
        // Gone first: a reader that has not come to it yet finds no pipe that nobody writes to.
        std::fs::remove_file(&addresses).unwrap();
        drop(held);
    });
    assert_eq!(running(&*server.runtime), ["rev_2"], "it was not gone over");
    let carries = server.agent.table.gone_over();
    assert_eq!(carries, Some(tag(&routing("rev_2", None).to_string())), "claims with the table before");
}

/// The router holds a leaving app's visitors until it has stopped here, which waits for the claim loop.
#[test]
fn an_app_that_is_to_leave_is_served_here_until_the_claim_loop_comes_to_it() {
    let server = Server::new("agent-follows-move", routing("rev_1", None), Plane::default());
    server.agent.sync().unwrap();
    let leaves = |agent: &Agent| agent.last_routes().unwrap().routes[0].moving.is_some();
    let leaving = routing("rev_1", Some(json!({"part": "leaving", "id": "mov_1"})));
    server.plane.routes(leaving);
    server.read_beside();
    assert!(!leaves(&server.agent), "its visitors are held for as long as another app takes to listen");
    server.agent.go_over_what_moved().unwrap();
    assert!(leaves(&server.agent));
    assert!(running(&*server.runtime).is_empty());
    server.read_beside();
    assert!(leaves(&server.agent), "served here again after it was let go of");
}
