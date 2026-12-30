//! The agent beside the service of `specs/tla/DiskFloor.tla`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use serde_json::json;
use weft_contracts::ServiceState;
use weft_domain::FreeDisk;
use weft_ports::Runtime;
use weft_testkit::runtime::long_running;

use super::*;
use crate::claimed::beside_a_job::build;
use crate::services::running::tests::{DB, Server, said, steps, tell, told};
use crate::services::work::tests::{Backed, HOUR, work};

const APP: &str = "prj_1.rev_1.worker";
/// The percent of the disk that is free under the floor, under twice the floor and above that.
const SHORT: u64 = 5;
const NEAR: u64 = 15;
const CLEAR: u64 = 25;

/// A server with a database that runs, and the agent there now, on a disk `free` percent free.
struct Filling {
    server: Server,
    agent: Agent,
    running: Running,
    free: Arc<AtomicU64>,
}

fn on_a_disk(server: &Server, free: &Arc<AtomicU64>) -> (Agent, Running) {
    let free = Arc::clone(free);
    let agent = server.agent().0.with_disk(move |_| {
        let bytes_free = free.load(Ordering::SeqCst) << 30;
        Some(FreeDisk { bytes_free, bytes_total: 100 << 30, files_free: 1 << 20, files_total: 1 << 20 })
    });
    let running = Running::of(&agent, DB).unwrap();
    (agent, running)
}

impl Filling {
    fn up(name: &str) -> Self {
        let (server, free) = (Server::new(name), Arc::new(AtomicU64::new(CLEAR)));
        let (agent, running) = on_a_disk(&server, &free);
        let mut filling = Self { server, agent, running, free };
        filling.is_told();
        steps(&mut filling.running, 3);
        assert!(matches!(said(&filling.agent), Some(ServiceState::Running { .. })));
        filling
    }

    fn is_told(&self) {
        tell(&self.agent, &json!([told(DB, &json!({}))]));
    }

    fn next_agent(&mut self) {
        (self.agent, self.running) = on_a_disk(&self.server, &self.free);
    }

    fn free(&self, percent: u64) {
        self.free.store(percent, Ordering::SeqCst);
    }

    /// A look at the disk, and whatever it began.
    fn look(&self) {
        self.agent.look_at_disk();
        self.agent.threads_beside().under_way().into_iter().for_each(|thread| thread.join().unwrap());
    }

    fn writes(&self, path: &str, bytes: usize) {
        std::fs::write(self.server.data.path().join(path), vec![b'x'; bytes]).unwrap();
    }

    /// Two looks under the floor, between which the database grows.
    fn fills(&self) {
        self.free(SHORT);
        self.look();
        self.writes("services/svc_1/data/table", 1_000);
        self.look();
    }

    fn runs(&self) -> Vec<String> {
        self.server.runtime.processes().unwrap().into_iter().map(|(id, _)| id).collect()
    }

    fn folder(&self) -> &ServiceFolder {
        &self.running.folder
    }

    #[track_caller]
    fn stopped(&self) -> String {
        match said(&self.agent) {
            Some(ServiceState::Stopped { why }) => why.as_str().to_owned(),
            other => panic!("it is said to be {other:?}"),
        }
    }
}

fn aged(path: &Path) {
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - HOUR).unwrap();
}

#[test]
fn an_app_that_grew_at_all_goes_before_the_service_that_grew_most() {
    let db = Filling::up("filling-app-first");
    build(&db.server.data, "rev_1");
    aged(&db.server.data.path().join("builds/prj_1/rev_1.deploy.json"));
    db.server.runtime.start(&long_running(APP, &db.server.data)).unwrap();
    db.free(SHORT);
    db.look();
    db.writes("builds/prj_1/rev_1/log", 1);
    db.writes("services/svc_1/data/table", 1_000);
    db.look();
    assert_eq!(db.runs(), [DB], "the app went");
    db.look();
    assert_eq!(db.runs(), [DB], "nothing has grown since");
    db.writes("services/svc_1/data/table", 1_001);
    db.look();
    assert!(db.runs().is_empty());
    assert!(db.server.has("data/table") && db.server.has("rootfs") && db.server.has("image.json"));
}

/// `StartsWithRoom`, `ServiceIsStopped` and `ServiceRunsAgain`, with `Restart` while it is stopped.
#[test]
fn one_the_floor_stopped_starts_again_once_the_disk_is_above_twice_the_floor_and_not_before() {
    let mut db = Filling::up("filling-again");
    let runs = said(&db.agent);
    db.fills();
    assert!(db.runs().is_empty());
    for agent in ["this one", "the next"] {
        for percent in [SHORT, NEAR, SHORT, NEAR] {
            db.free(percent);
            steps(&mut db.running, 2);
            db.look();
            assert!(db.runs().is_empty() && db.server.made() == 1, "{agent}, {percent}%");
            let why = db.stopped();
            assert!(why.contains("5% of its space is free, and it keeps 10% free"), "{why}");
            assert!(why.contains("Its data is kept. Make room on that disk"), "{why}");
            assert!(!why.contains("it ended"), "the floor's stop is no end of its own: {why}");
        }
        assert_eq!(db.server.named(), None, "the router sends nobody there");
        db.next_agent();
        steps_untold(&mut db);
        db.is_told();
    }
    db.free(CLEAR);
    steps(&mut db.running, 3);
    assert_eq!((said(&db.agent), db.server.made()), (runs, 2), "by itself, on the same port");
    assert_eq!(std::fs::read(db.folder().data().join("table")).unwrap().len(), 1_000);
}

fn steps_untold(db: &mut Filling) {
    db.free(CLEAR);
    assert!(!db.running.step(Instant::now), "told nothing, it starts nothing");
    db.free(NEAR);
}

#[test]
fn one_this_agent_was_not_told_of_yet_is_stopped_too_and_again_until_it_is() {
    let mut db = Filling::up("filling-untold");
    db.next_agent();
    db.server.runtime.cannot_stop(Some("the runtime service does not answer"));
    db.fills();
    assert_eq!(db.runs(), [DB]);
    db.server.runtime.cannot_stop(None);
    db.look();
    assert!(db.runs().is_empty(), "though it wrote nothing more");
}

/// What the agent before had no time to stop.
#[test]
fn one_written_down_as_stopped_that_still_runs_is_stopped_before_it_is_said_or_started() {
    let mut db = Filling::up("filling-cut-off");
    db.folder().note_filled("it was filling the disk").unwrap();
    db.server.runtime.cannot_stop(Some("the runtime service does not answer"));
    steps(&mut db.running, 2);
    assert!(matches!(said(&db.agent), Some(ServiceState::Running { .. })), "it runs yet");
    db.server.runtime.cannot_stop(None);
    db.free(NEAR);
    steps(&mut db.running, 1);
    assert_eq!((db.runs().len(), db.stopped().as_str()), (0, "it was filling the disk"));
}

/// The floor picks one that runs, which may exit and be on its way to a start by the time it is written down.
#[test]
fn a_start_under_way_as_the_floor_writes_the_stop_down_starts_nothing() {
    let mut db = Filling::up("filling-turn");
    db.server.runtime.exit(DB, Some(1), "crashed");
    steps(&mut db.running, 1);
    let folder = db.folder().clone();
    // The disk is looked at once more just before a start.
    db.agent = db.agent.with_disk(move |_| {
        folder.note_filled("it was filling the disk").unwrap();
        None
    });
    db.running.floor = Arc::clone(&db.agent.floor);
    // ast-grep-ignore: test-limit-counts-a-halt (no wait: the time the agent is told it is)
    let later = Instant::now() + Duration::from_secs(5);
    assert!(db.running.step(|| later) && db.folder().filled().is_some());
    assert_eq!(db.server.made(), 1);
}

#[test]
fn all_its_data_and_dumps_count_and_of_its_filesystem_what_changed_since_it_was_fetched() {
    let db = Filling::up("filling-counts");
    let kept = db.server.data.path().join("services/svc_1/image.json");
    aged(&kept);
    aged_all(&db.folder().rootfs());
    db.writes("services/svc_1/data/old", 1_000);
    aged(&db.folder().data().join("old"));
    let written = |db: &Filling| db.agent.services_written(&BTreeMap::new()).unwrap()[DB];
    let before = written(&db);
    assert_eq!((before.bytes, before.files), (1_000, 2), "a file from before too, and its output");
    db.writes("services/svc_1/data/old", 1_000);
    assert_eq!(written(&db), before, "a page written in place is no growth");
    db.writes("services/svc_1/dumps/dump", 200);
    db.writes("services/svc_1/rootfs/tmp", 30);
    db.server.runtime.print(DB, "four");
    let after = written(&db);
    assert_eq!((after.bytes, after.files), (1_234, 4));
}

fn aged_all(folder: &Path) {
    for file in std::fs::read_dir(folder).unwrap() {
        aged(&file.unwrap().path());
    }
}

/// Puts something that cannot be looked at, also by root, where `path` of the service is, and what was there back.
fn cannot_look_at(db: &Filling, path: &str, cannot: bool) {
    let (there, away) = (db.folder().path().join(path), db.folder().path().join("away"));
    if cannot {
        std::fs::rename(&there, &away).unwrap();
        // A folder that is a file cannot be opened, and a link to itself leads to no time it was written.
        if path == "image.json" {
            std::os::unix::fs::symlink(&there, &there).unwrap();
        } else {
            std::fs::write(&there, "no folder").unwrap();
        }
    } else {
        std::fs::remove_file(&there).unwrap();
        std::fs::rename(&away, &there).unwrap();
    }
}

/// Under the floor, one look at which `fails` cannot be looked at, between looks that work.
#[track_caller]
fn is_no_growth_after_a_look_that_failed(fails: &str) {
    let db = Filling::up(&format!("filling-unread-{fails}"));
    aged(&db.folder().path().join("image.json"));
    db.writes("services/svc_1/data/table", 1_000);
    db.writes("services/svc_1/rootfs/tmp", 1_000);
    db.server.runtime.print(DB, "ready");
    let cannot = |cannot: bool| match fails {
        "output" => db.server.runtime.cannot_size_output(cannot.then_some(DB)),
        path => cannot_look_at(&db, path, cannot),
    };
    db.free(SHORT);
    db.look();
    cannot(true);
    db.look();
    cannot(false);
    db.look();
    assert_eq!(db.runs(), [DB], "it wrote nothing");
    db.writes("services/svc_1/data/table", 1_001);
    db.look();
    assert!(db.runs().is_empty(), "it is judged again");
}

#[test]
fn data_that_could_not_be_walked_at_one_look_is_no_growth_at_the_next() {
    is_no_growth_after_a_look_that_failed("data");
}

#[test]
fn a_filesystem_that_could_not_be_opened_at_one_look_is_no_growth_at_the_next() {
    is_no_growth_after_a_look_that_failed("rootfs");
}

#[test]
fn a_filesystem_of_which_it_could_not_be_read_when_it_was_fetched_is_no_growth_at_the_next_look() {
    is_no_growth_after_a_look_that_failed("image.json");
}

#[test]
fn output_that_could_not_be_sized_at_one_look_is_no_growth_at_the_next() {
    is_no_growth_after_a_look_that_failed("output");
}

#[test]
fn what_a_service_wrote_while_it_could_not_be_measured_counts_once_it_can() {
    let db = Filling::up("filling-unread-grew");
    db.free(SHORT);
    db.look();
    db.server.runtime.cannot_size_output(Some(DB));
    db.writes("services/svc_1/data/table", 1_000);
    db.look();
    assert_eq!(db.runs(), [DB], "it cannot be told");
    db.server.runtime.cannot_size_output(None);
    db.look();
    assert!(db.runs().is_empty(), "it grew since it was last measured");
}

#[test]
fn a_service_that_cannot_be_measured_is_left_out_and_an_app_that_grew_is_stopped() {
    let db = Filling::up("filling-unread-app");
    build(&db.server.data, "rev_1");
    aged(&db.server.data.path().join("builds/prj_1/rev_1.deploy.json"));
    db.server.runtime.start(&long_running(APP, &db.server.data)).unwrap();
    db.free(SHORT);
    db.look();
    cannot_look_at(&db, "dumps", true);
    assert_eq!(db.agent.services_written(&BTreeMap::new()), Some(BTreeMap::new()));
    db.writes("builds/prj_1/rev_1/log", 1);
    db.look();
    assert_eq!(db.runs(), [DB]);
}

#[test]
fn a_file_that_is_gone_is_none_and_one_that_cannot_be_read_an_error() {
    assert_eq!(unless_gone(Ok(7)).unwrap(), Some(7));
    assert_eq!(unless_gone::<u64>(Err(ErrorKind::NotFound.into())).unwrap(), None);
    for kind in [ErrorKind::PermissionDenied, ErrorKind::Other] {
        assert_eq!(unless_gone::<u64>(Err(kind.into())).unwrap_err().kind(), kind);
    }
}

#[test]
fn a_folder_that_is_not_there_and_an_image_not_fetched_yet_count_as_nothing() {
    let db = Filling::up("filling-not-there");
    aged(&db.folder().path().join("image.json"));
    db.writes("services/svc_1/data/table", 1_000);
    db.writes("services/svc_1/rootfs/tmp", 30);
    std::fs::remove_dir(db.folder().dumps()).unwrap();
    std::fs::remove_file(db.folder().path().join("image.json")).unwrap();
    let written = db.agent.services_written(&BTreeMap::new()).unwrap()[DB];
    assert_eq!((written.bytes, written.files), (1_000, 2), "its data and its output");
}

#[test]
fn a_backup_in_hand_goes_first_with_its_dump_also_one_on_its_way_to_the_bucket() {
    for (gate, on_its_way) in [("command", false), ("bucket", true)] {
        let mut db = Backed::up(&format!("filling-backup-{gate}"));
        db.gates.shut(gate);
        db.tells(Some(work("w1")));
        db.looks(1);
        db.soon(|db| db.dumps() == 1 && db.server.has("sending") == on_its_way);
        db.full.store(true, Ordering::SeqCst);
        db.agent.look_at_disk();
        std::fs::write(db.server.data.path().join("services/svc_1/data/table"), "rows").unwrap();
        db.agent.look_at_disk();
        assert_eq!(db.running.folder.filled(), None, "{gate}: the backup goes first");
        assert!(db.failed("w1").contains("disk is nearly full"), "{gate}");
        assert_eq!(db.dumps(), 0, "{gate}");
        db.gates.open(gate);
        assert_eq!(db.object("w1"), None, "{gate}");
    }
}

#[test]
fn a_dump_that_does_not_go_holds_the_floor_up_for_ten_looks_and_no_longer() {
    let db = Filling::up("filling-stuck");
    db.look();
    db.writes("services/svc_1/dumps/left", 10);
    db.free(SHORT);
    for look in 0..12 {
        assert_eq!(db.folder().filled(), None, "after {look} looks");
        db.writes("services/svc_1/data/table", 1_000 + look);
        db.look();
    }
    assert!(db.folder().filled().is_some(), "the eleventh measured, and the twelfth found it grown");
}

#[test]
fn a_dump_that_is_sent_gives_its_room_back_as_it_is_removed() {
    let db = Filling::up("filling-sent");
    std::fs::create_dir_all(db.folder().sending()).unwrap();
    db.writes("services/svc_1/sending/dump", 1_000);
    db.writes("services/svc_1/data/table", 1_000);
    // A link where a dump would be leads to a file that is no dump.
    std::os::unix::fs::symlink(db.folder().data().join("table"), db.folder().sending().join("link")).unwrap();
    let sends = std::fs::File::open(db.folder().sending().join("dump")).unwrap();
    crate::services::backing_up::remove_dumps(db.folder()).unwrap();
    assert_eq!((sends.metadata().unwrap().len(), db.folder().has_dump()), (0, false));
    assert_eq!(std::fs::metadata(db.folder().data().join("table")).unwrap().len(), 1_000);
}
