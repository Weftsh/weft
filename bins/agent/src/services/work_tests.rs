//! The agent beside `specs/tla/ServiceOps.tla`, on a clock of its own: one work at a time, each begun once, over by its
//! end, and said to have failed only once nothing of it runs.

use std::collections::BTreeSet;
use std::sync::Mutex;

use serde_json::{Value, json};
use weft_adapter_fakes::{ManualClock, MemoryStore};
use weft_contracts::ServiceWorkEnd;
use weft_domain::FreeDisk;
use weft_ports::{CommandOutcome, ObjectStore, Runtime};
use weft_testkit::block_on;
use weft_testkit::traced::{heard_on_every_thread, traced};

use super::*;
use crate::Agent;
use crate::services::running::tests::{DB, Server, tell, told};

const KEY: &str = "made-up-bucket-key";
const NOW: u64 = 1_800_000_000_000;
const HOUR: Duration = Duration::from_secs(3_600);
pub(crate) const ROWS: &[u8] = b"PGDMP all the rows";

/// The work `id`, over an hour after `NOW`.
pub(crate) fn work(id: &str) -> Value {
    json!({
        "id": id, "until": NOW + 3_600_000, "object": object(id),
        "task": { "kind": "back_up", "command": ["pg_dump", "--file={path}", "neondb"] },
        "bucket": {
            "endpoint": "https://s3.test", "region": "eu", "bucket": "acme", "prefix": "weft",
            "access_key_id": "AK", "secret_access_key": KEY,
        },
    })
}

/// As the control plane names it (`MarketplaceService::new_backup`).
fn object(id: &str) -> String {
    format!("marketplace/team_1/db/{id}.dump")
}

pub(crate) fn ends(code: Option<i32>, printed: &str) -> CommandOutcome {
    let (succeeded, output_tail) = (code == Some(0), printed.to_owned());
    CommandOutcome { succeeded, exit_code: code, timed_out: false, output_tail }
}

/// Where a gate named here is shut, whatever comes to it waits.
#[derive(Default)]
struct Gates(Mutex<BTreeSet<&'static str>>);

impl Gates {
    fn shut(&self, gate: &'static str) {
        self.0.lock().unwrap().insert(gate);
    }

    fn open(&self, gate: &str) {
        self.0.lock().unwrap().remove(gate);
    }

    fn pass(&self, gate: &str) {
        while self.0.lock().unwrap().contains(gate) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// A server with a database that runs, whose dumps are `ROWS`, and the agent there now. The gate `command` holds up a
/// dump until the next command in the service, and the gate `bucket` one on its way there.
pub(crate) struct Backed {
    pub(crate) server: Server,
    pub(crate) store: Arc<MemoryStore>,
    pub(crate) agent: Agent,
    pub(crate) running: Running,
    pub(crate) full: Arc<AtomicBool>,
    gates: Arc<Gates>,
    clock: Arc<ManualClock>,
    began: Instant,
    after: Duration,
}

impl Backed {
    pub(crate) fn up(name: &str) -> Self {
        heard_on_every_thread();
        let server = Server::new(name);
        let (gates, dumps) = (Arc::new(Gates::default()), server.data.path().join("services/svc_1/dumps"));
        let held = Arc::clone(&gates);
        server.runtime.commands_end(move |_, words| {
            if words == ["true"] {
                held.open("command");
                return ends(Some(0), "");
            }
            let name = words[1].strip_prefix("--file=/var/lib/weft-dumps/").unwrap();
            std::fs::write(dumps.join(name), ROWS).unwrap();
            let is_held = held.0.lock().unwrap().contains("command");
            held.pass("command");
            if is_held { ends(None, "") } else { ends(Some(0), "") }
        });
        let (store, full, clock) =
            (Arc::new(MemoryStore::default()), Arc::default(), Arc::new(ManualClock::at(NOW)));
        let (agent, running) = Self::agent(&server, &store, &full, &gates, &clock);
        let mut backed = Self {
            server,
            store,
            agent,
            running,
            full,
            gates,
            clock,
            began: Instant::now(),
            after: Duration::ZERO,
        };
        backed.tells(None);
        backed.looks(3);
        assert_eq!(backed.state(), "running");
        backed
    }

    fn agent(
        server: &Server,
        store: &Arc<MemoryStore>,
        full: &Arc<AtomicBool>,
        gates: &Arc<Gates>,
        clock: &Arc<ManualClock>,
    ) -> (Agent, Running) {
        struct Shared(Arc<ManualClock>);
        impl weft_ports::Clock for Shared {
            fn now(&self) -> Timestamp {
                self.0.now()
            }
        }
        let (store, full, gates) = (Arc::clone(store), Arc::clone(full), Arc::clone(gates));
        // Only while nothing else holds its apps can it be given a clock.
        let (agent, _) = server.agent();
        let agent = agent.with_clock(Shared(Arc::clone(clock)));
        let agent = agent.with_buckets(move |bucket| {
            assert_eq!(bucket.secret_access_key, KEY);
            gates.pass("bucket");
            Ok(Arc::clone(&store))
        });
        let agent = agent.with_disk(move |_| {
            let (bytes_free, files) = (if full.load(Ordering::SeqCst) { 0 } else { 90 << 30 }, 1 << 20);
            Some(FreeDisk { bytes_free, bytes_total: 100 << 30, files_free: files, files_total: files })
        });
        let running = Running::of(&agent, DB).unwrap();
        (agent, running)
    }

    /// The agent stops as a process does, and the next one is told the same.
    fn next_agent(&mut self, work: Option<Value>) {
        let (agent, running) = Self::agent(&self.server, &self.store, &self.full, &self.gates, &self.clock);
        (self.agent, self.running) = (agent, running);
        self.tells(work);
    }

    pub(crate) fn tells(&self, work: Option<Value>) {
        let more = work.map_or(json!({}), |work| json!({ "work": work }));
        tell(&self.agent, &json!([told(DB, &more)]));
    }

    pub(crate) fn passes(&mut self, time: Duration) {
        self.clock.advance(time);
        self.after += time;
    }

    pub(crate) fn looks(&mut self, times: usize) {
        let now = self.began + self.after;
        (0..times).for_each(|_| assert!(self.running.step(|| now)));
    }

    /// The newest word on the service; null until there is one.
    fn word(&self) -> Value {
        let (words, _) =
            self.agent.services.saying.due(self.agent.services.told.last().as_deref(), Instant::now());
        serde_json::to_value(words.first()).unwrap()
    }

    fn state(&self) -> String {
        self.word()["state"]["is"].as_str().unwrap().to_owned()
    }

    /// Looks until the work `id` is said to have ended.
    pub(crate) fn ended(&mut self, id: &str) -> ServiceWorkEnd {
        let asked = Instant::now();
        while self.word()["ended"]["id"] != id {
            assert!(asked.elapsed() < Duration::from_secs(20), "it does not end: {}", self.word());
            self.looks(1);
            std::thread::sleep(Duration::from_millis(1));
        }
        serde_json::from_value(self.word()["ended"]["end"].clone()).unwrap()
    }

    #[track_caller]
    pub(crate) fn failed(&mut self, id: &str) -> String {
        match self.ended(id) {
            ServiceWorkEnd::Failed { why } => why.as_str().to_owned(),
            other => panic!("{other:?}"),
        }
    }

    /// The commands run so far: a dump by its database, and what stops one.
    fn commands(&self) -> Vec<String> {
        self.server
            .runtime
            .commands_run()
            .into_iter()
            .map(|(words, _)| words.last().unwrap().clone())
            .collect()
    }

    /// Waits until `seen`, with no look meanwhile.
    fn soon(&self, seen: impl Fn(&Self) -> bool) {
        let asked = Instant::now();
        while !seen(self) {
            assert!(asked.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    pub(crate) fn dumps(&self) -> usize {
        let folder = self.server.data.path().join("services/svc_1");
        let in_it = |name: &str| std::fs::read_dir(folder.join(name)).map_or(0, Iterator::count);
        in_it("dumps") + in_it("sending")
    }

    pub(crate) fn object(&self, id: &str) -> Option<Vec<u8>> {
        block_on(self.store.get(&ObjectKey::parse(&object(id)).unwrap())).unwrap()
    }
}

#[test]
fn each_work_is_begun_once_and_one_at_a_time_while_the_service_answers() {
    let mut db = Backed::up("service-work-once");
    let port = db.server.named();
    db.gates.shut("bucket");
    db.tells(Some(work("w1")));
    db.looks(1);
    db.soon(|db| db.commands() == ["neondb"]);
    db.looks(3);
    assert_eq!((db.state(), db.server.named()), ("running".to_owned(), port), "its apps reach it");
    assert!(db.word().get("ended").is_none(), "it is not in the bucket yet: {}", db.word());
    db.gates.open("bucket");
    assert!(matches!(db.ended("w1"), ServiceWorkEnd::BackedUp { .. }));
    db.looks(5);
    assert_eq!(db.commands(), ["neondb"], "asked still, as the word was not heard yet");
    db.tells(None);
    db.looks(2);
    assert_eq!(db.word()["ended"]["id"], "w1", "it is said again with every word");
    db.tells(Some(work("w2")));
    assert!(matches!(db.ended("w2"), ServiceWorkEnd::BackedUp { .. }));
    assert_eq!((db.commands().len(), db.server.made()), (2, 1));
}

#[test]
fn a_command_is_given_until_shortly_before_the_end_and_none_begins_after_that() {
    let mut db = Backed::up("service-work-limit");
    db.passes(HOUR / 2);
    db.tells(Some(work("w1")));
    db.ended("w1");
    assert_eq!(db.server.runtime.commands_run()[0].1, HOUR / 2 - SPARE);
    let mut far = work("w2");
    far["until"] = json!(NOW * 2);
    db.tells(Some(far));
    db.ended("w2");
    assert_eq!(
        db.server.runtime.commands_run()[1].1,
        WORK_LASTS - SPARE,
        "this server's clock is far behind"
    );
    db.passes(HOUR / 2 - SPARE);
    db.tells(Some(work("w3")));
    assert_eq!(db.failed("w3"), END_CAME);
    assert_eq!(db.commands().len(), 2);
}

/// `Lapse`: the next may begin at once, and what was let go of is never said to be done.
#[test]
fn a_dump_still_on_its_way_at_the_end_is_not_said_to_be_there() {
    let mut db = Backed::up("service-work-late");
    db.gates.shut("bucket");
    db.tells(Some(work("w1")));
    db.looks(1);
    db.soon(|db| db.server.has("sending") && db.dumps() == 1);
    db.passes(HOUR - Duration::from_secs(1));
    db.looks(1);
    assert!(db.word().get("ended").is_none());
    db.passes(Duration::from_secs(1));
    db.looks(1);
    assert_eq!((db.failed("w1").as_str(), db.dumps()), (END_CAME, 0));
    db.gates.open("bucket");
    db.agent.threads_beside().under_way().into_iter().for_each(|thread| thread.join().unwrap());
    db.looks(3);
    assert_eq!((db.failed("w1").as_str(), db.dumps()), (END_CAME, 0));
    assert_eq!(db.commands(), ["neondb"], "its command had ended: nothing is stopped");
}

#[test]
fn a_command_whose_work_is_no_longer_asked_for_is_stopped_before_the_next_begins() {
    let mut db = Backed::up("service-work-dropped");
    db.gates.shut("command");
    db.tells(Some(work("w1")));
    db.looks(1);
    db.soon(|db| db.dumps() == 1);
    db.tells(Some(work("w2")));
    db.looks(1);
    assert_eq!((db.failed("w1").as_str(), db.dumps()), (END_CAME, 0));
    let mut commands = db.commands();
    commands.dedup();
    assert_eq!(commands, ["neondb", "true"]);
    assert!(matches!(db.ended("w2"), ServiceWorkEnd::BackedUp { .. }));
}

/// `FailedIsOver`: a stop may reach the runtime before the command does, which then runs after it.
#[test]
fn a_command_that_is_stopped_is_not_said_to_have_failed_before_it_is_back() {
    let mut db = Backed::up("service-work-back");
    let gates = Arc::clone(&db.gates);
    gates.shut("command");
    db.server.runtime.commands_end(move |_, words| {
        if words != ["true"] {
            gates.pass("command");
        }
        ends(None, "")
    });
    db.tells(Some(work("w1")));
    db.looks(1);
    db.full.store(true, Ordering::SeqCst);
    db.looks(3);
    assert!(db.word().get("ended").is_none(), "it runs yet: {}", db.word());
    db.full.store(false, Ordering::SeqCst);
    db.gates.open("command");
    assert!(db.failed("w1").contains("disk"), "why it was stopped, and not that it was");
}

/// `Die`, `Stop` and `Admit`.
#[test]
fn an_agent_that_restarted_stops_what_is_left_says_that_it_failed_and_does_not_begin_again() {
    for still_asked in [true, false] {
        let mut db = Backed::up("service-work-restarted");
        db.gates.shut("command");
        db.tells(Some(work("w1")));
        db.looks(1);
        db.soon(|db| db.dumps() == 1);
        db.next_agent(still_asked.then(|| work("w1")));
        db.server.runtime.cannot_run_services("the runtime service does not answer");
        let ((), lines) = traced(|| db.looks(4));
        assert!(db.word().get("ended").is_none(), "its command may still run: {}", db.word());
        let stuck = |line: &&weft_testkit::traced::TracedEvent| line.message().contains("trying again");
        assert_eq!(lines.iter().filter(stuck).count(), 1, "said once: {lines:?}");
        db.server.runtime.can_run_services();
        db.looks(2);
        assert_eq!((db.commands(), db.dumps()), (vec!["neondb".to_owned(), "true".to_owned()], 0));
        if still_asked {
            assert_eq!(db.failed("w1"), RESTARTED);
        } else {
            assert!(db.word().get("ended").is_none(), "nobody asks");
        }
        db.next_agent(Some(work("w1")));
        assert_eq!(db.failed("w1"), RESTARTED, "nor does the one after it begin it again");
        db.tells(Some(work("w2")));
        assert!(matches!(db.ended("w2"), ServiceWorkEnd::BackedUp { .. }));
        assert_eq!(db.commands().iter().filter(|command| *command == "neondb").count(), 2);
    }
}

#[test]
fn one_that_ended_as_the_agent_stopped_is_not_begun_again() {
    let mut db = Backed::up("service-work-unheard");
    db.tells(Some(work("w1")));
    db.ended("w1");
    db.next_agent(Some(work("w1")));
    assert_eq!(db.failed("w1"), RESTARTED);
    assert_eq!(db.commands(), ["neondb", "true"]);
}

#[test]
fn one_asked_for_while_the_service_is_down_waits_for_it_until_the_end() {
    let mut db = Backed::up("service-work-down");
    db.server.runtime.exit(DB, Some(1), "crashed");
    db.tells(Some(work("w1")));
    db.looks(1);
    assert!(db.commands().is_empty() && db.word().get("ended").is_none());
    db.passes(Duration::from_secs(2));
    assert!(matches!(db.ended("w1"), ServiceWorkEnd::BackedUp { .. }), "it was started again");
    db.server.runtime.exit(DB, Some(1), "crashed");
    db.tells(Some(work("w2")));
    db.looks(1);
    db.passes(HOUR);
    db.looks(1);
    assert_eq!(db.failed("w2"), END_CAME);

    db.running.folder.note_given_up("it never listened").unwrap();
    db.server.runtime.stop(DB).unwrap();
    db.next_agent(Some(
        json!({ "until": NOW * 2, "id": "w3", "object": object("w3"), "bucket": work("w3")["bucket"],
        "task": work("w3")["task"] }),
    ));
    db.looks(2);
    assert_eq!((db.failed("w3").as_str(), db.state().as_str()), (NOT_RUNNING, "failed"));
}
