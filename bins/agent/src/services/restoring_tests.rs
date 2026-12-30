//! The restores of `specs/tla/ServiceOps.tla`: nothing runs of a dump that is not the one that was made, and whatever
//! becomes of a restore, the data is the old or the new and nothing of the other is left (`Reads`, `Refuse`, `Tidy`).

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use weft_adapter_crypto::sha256_hex;
use weft_contracts::ServiceWorkEnd;
use weft_domain::ObjectKey;
use weft_ports::{CommandOutcome, ObjectStore, StoreOperation};
use weft_testkit::block_on;

use super::*;
use crate::services::running::tests::DB;
use crate::services::work::tests::{Backed, HOUR, ROWS, ends, many_files, work};

/// What the service holds, and what a restore has made beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Holds {
    data: Vec<u8>,
    beside: Option<Vec<u8>>,
}

fn holds(data: &[u8]) -> Holds {
    Holds { data: data.to_vec(), beside: None }
}

/// The restore `id` of a dump of `ROWS`.
fn restore(id: &str) -> Value {
    let mut work = work(id);
    let command = ["sh", "restore.sh", "{path}"];
    work["task"] =
        json!({ "kind": "restore", "command": command, "bytes": ROWS.len(), "sha256": sha256_hex(ROWS) });
    work
}

fn in_the_bucket(db: &Backed, id: &str, bytes: &[u8]) {
    let object = ObjectKey::parse(work(id)["object"].as_str().unwrap()).unwrap();
    block_on(db.store.put(&object, bytes.to_vec())).unwrap();
}

/// A service whose restore does as `RestoreBy::Run` says, and which ends as `halfway` answers once the new data is made
/// beside the old. The gate `command` holds it up there until the next command, which kills it.
fn service(
    name: &str,
    halfway: impl Fn() -> Option<CommandOutcome> + Send + Sync + 'static,
) -> (Backed, Arc<Mutex<Holds>>) {
    let db = Backed::up(name);
    let held = Arc::new(Mutex::new(holds(b"old")));
    let (service, gates) = (Arc::clone(&held), Arc::clone(&db.gates));
    let dumps = db.server.data.path().join("services/svc_1/dumps");
    db.server.runtime.commands_end(move |_, words| {
        if words == ["true"] {
            gates.open("command");
            return ends(Some(0), "");
        }
        let Ok(dump) = std::fs::read(dumps.join(words[2].rsplit('/').next().unwrap())) else {
            service.lock().unwrap().beside = None;
            return ends(Some(NOTHING_TO_RESTORE), "There is no dump to restore.");
        };
        service.lock().unwrap().beside = Some(dump.clone());
        if gates.pass("command") {
            return ends(None, "");
        }
        if let Some(end) = halfway() {
            return end;
        }
        *service.lock().unwrap() = holds(&dump);
        ends(Some(0), "")
    });
    (db, held)
}

fn commands(db: &Backed) -> usize {
    db.server.runtime.commands_run().len()
}

#[test]
fn a_service_is_restored_from_the_dump_that_was_made_and_the_dump_goes() {
    let (mut db, held) = service("service-restore", || None);
    in_the_bucket(&db, "w1", ROWS);
    db.tells(Some(restore("w1")));
    assert_eq!(db.ended("w1"), ServiceWorkEnd::Restored);
    db.looks(3);
    assert_eq!((held.lock().unwrap().clone(), db.dumps(), commands(&db)), (holds(ROWS), 0, 1));
    assert!(!db.server.has(RESTORING), "it left nothing, so nothing is to be removed");
    let (words, limit) = db.server.runtime.commands_run().remove(0);
    assert!(words[2].starts_with("/var/lib/weft-dumps/"), "{words:?}");
    assert!(limit < HOUR && limit > HOUR / 2, "what is left of its time once the dump is here: {limit:?}");
}

/// What the container left in the dump's place may take long to remove, also where the command never ran.
#[test]
fn a_restore_has_ended_only_once_its_dump_is_off_the_disk() {
    let mut db = Backed::up("service-restore-slow-to-remove");
    let dumps = db.server.data.path().join("services/svc_1/dumps");
    let leaves = dumps.clone();
    db.server.runtime.commands_end(move |_, words| {
        let dump = leaves.join(words[2].rsplit('/').next().unwrap());
        std::fs::remove_file(&dump).unwrap();
        many_files(&dump);
        ends(Some(0), "")
    });
    in_the_bucket(&db, "w1", ROWS);
    db.tells(Some(restore("w1")));
    assert_eq!((db.ended("w1"), db.dumps()), (ServiceWorkEnd::Restored, 0));
    in_the_bucket(&db, "w2", ROWS);
    many_files(&dumps.join(sha256_hex(b"w2")));
    db.tells(Some(restore("w2")));
    assert!(db.failed("w2").starts_with("cannot hand the dump to the service: "));
    assert_eq!((db.dumps(), commands(&db)), (0, 1));
}

/// Whoever may write to the bucket may change what is there.
#[test]
fn a_dump_that_is_not_the_one_that_was_made_is_refused_and_nothing_runs() {
    let (mut db, held) = service("service-restore-changed", || None);
    let mut changed = ROWS.to_vec();
    changed[7] ^= 1;
    for (id, object) in [("w1", changed), ("w2", [ROWS, b"more"].concat()), ("w3", Vec::new())] {
        in_the_bucket(&db, id, &object);
        db.tells(Some(restore(id)));
        let found = if object.len() > ROWS.len() {
            // It is read no further, so nobody knows its digest.
            format!("it is larger than the dump's {} bytes", ROWS.len())
        } else {
            format!(
                "it has {} bytes and the SHA-256 {}, and the dump had {} bytes and {}",
                object.len(),
                sha256_hex(&object),
                ROWS.len(),
                sha256_hex(ROWS)
            )
        };
        let why =
            format!("what the bucket holds is not the dump that was made, so nothing of it was run: {found}");
        assert_eq!(db.failed(id), why);
    }
    db.tells(Some(restore("w4")));
    assert_eq!(db.failed("w4"), "the bucket does not hold the dump any more");
    db.store.deny(StoreOperation::Get);
    db.tells(Some(restore("w5")));
    assert!(db.failed("w5").starts_with("the dump did not come from the bucket: "));
    assert_eq!((held.lock().unwrap().clone(), db.dumps(), commands(&db)), (holds(b"old"), 0, 0));
}

#[test]
fn a_restore_that_fails_halfway_leaves_the_old_data_and_nothing_else_and_can_be_done_again() {
    let fails = Arc::new(Mutex::new(true));
    let asked = Arc::clone(&fails);
    let (mut db, held) = service("service-restore-fails", move || {
        asked
            .lock()
            .unwrap()
            .then(|| ends(Some(1), "permission denied to COPY to or from an external program"))
    });
    in_the_bucket(&db, "w1", ROWS);
    db.tells(Some(restore("w1")));
    let why = "its command exited with code 1. It printed:\npermission denied to COPY to or from an external program";
    assert_eq!(db.failed("w1"), why);
    assert_eq!((held.lock().unwrap().clone(), db.dumps()), (holds(b"old"), 0));
    assert!(!db.server.has(RESTORING));
    *fails.lock().unwrap() = false;
    in_the_bucket(&db, "w2", ROWS);
    db.tells(Some(restore("w2")));
    assert_eq!(db.ended("w2"), ServiceWorkEnd::Restored);
    assert_eq!(*held.lock().unwrap(), holds(ROWS));
}

#[test]
fn a_restore_that_reaches_its_end_is_stopped_and_what_it_made_is_removed() {
    let (mut db, held) = service("service-restore-end", || None);
    in_the_bucket(&db, "w1", ROWS);
    db.gates.shut("command");
    db.tells(Some(restore("w1")));
    db.looks(1);
    db.soon(|_| held.lock().unwrap().beside.is_some());
    db.passes(HOUR);
    assert_eq!(db.failed("w1"), END_CAME);
    assert_eq!((held.lock().unwrap().clone(), db.dumps()), (holds(b"old"), 0));
}

#[test]
fn what_a_restore_made_before_the_agent_restarted_is_removed_by_the_next_one() {
    for still_asked in [true, false] {
        let (mut db, held) = service("service-restore-restarted", || None);
        in_the_bucket(&db, "w1", ROWS);
        db.gates.shut("command");
        db.tells(Some(restore("w1")));
        db.looks(1);
        db.soon(|_| held.lock().unwrap().beside.is_some());
        db.next_agent(still_asked.then(|| restore("w1")));
        db.looks(3);
        assert_eq!((held.lock().unwrap().clone(), db.dumps()), (holds(b"old"), 0));
        assert!(!db.server.has(RESTORING));
        if still_asked {
            assert_eq!(db.failed("w1"), "the agent on its server started again in the middle of it");
        }
        in_the_bucket(&db, "w2", ROWS);
        db.tells(Some(restore("w2")));
        assert_eq!(db.ended("w2"), ServiceWorkEnd::Restored);
    }
}

/// `Late` in the model: its command would run beside the next work's.
#[test]
fn a_restore_whose_end_came_while_its_dump_was_on_its_way_never_begins() {
    let (mut db, held) = service("service-restore-late", || None);
    in_the_bucket(&db, "w1", ROWS);
    db.gates.shut("bucket");
    db.tells(Some(restore("w1")));
    db.looks(2);
    db.passes(HOUR);
    db.looks(1);
    assert_eq!(db.failed("w1"), END_CAME);
    db.gates.open("bucket");
    db.agent.threads_beside().under_way().into_iter().for_each(|thread| thread.join().unwrap());
    db.looks(3);
    assert_eq!((held.lock().unwrap().clone(), db.dumps(), commands(&db)), (holds(b"old"), 0, 0));
    assert!(!db.server.has(RESTORING));
}

/// Its database starts again after the kernel killed a part of it, say, and takes no command until then.
#[test]
fn what_could_not_be_removed_yet_is_tried_again_and_only_while_the_service_runs() {
    let mut db = Backed::up("service-restore-later");
    in_the_bucket(&db, "w1", ROWS);
    let dumps = db.server.data.path().join("services/svc_1/dumps");
    let busy = Arc::new(Mutex::new(true));
    let is_busy = Arc::clone(&busy);
    db.server.runtime.commands_end(move |_, words| {
        let has_dump = dumps.join(words[2].rsplit('/').next().unwrap()).exists();
        let is_busy = *is_busy.lock().unwrap();
        ends(Some(if has_dump || is_busy { 2 } else { NOTHING_TO_RESTORE }), "it is starting up")
    });
    db.tells(Some(restore("w1")));
    db.failed("w1");
    db.looks(3);
    assert_eq!(commands(&db), 2, "the restore, and what removes it once: not at every look");
    assert!(db.server.has(RESTORING));
    // The words with a dump there are a restore, long after its end.
    let (words, _) = db.server.runtime.commands_run().remove(0);
    let dump = words[2].rsplit('/').next().unwrap();
    std::fs::write(db.server.data.path().join("services/svc_1/dumps").join(dump), ROWS).unwrap();
    db.server.runtime.exit(DB, Some(1), "crashed");
    db.passes(Duration::from_secs(1));
    db.looks(1);
    assert_eq!(commands(&db), 2, "it does not run");
    *busy.lock().unwrap() = false;
    db.passes(Duration::from_secs(5));
    db.looks(4);
    assert_eq!((commands(&db), db.server.has(RESTORING)), (3, false));
}

/// The server of these tests has 80 GB free above its floor.
#[test]
fn too_little_free_disk_for_the_old_and_the_new_at_once_is_said_before_the_dump_is_fetched() {
    let (mut db, held) = service("service-restore-disk", || None);
    db.store.deny(StoreOperation::Get);
    let asks = |id: &str, gb: u64| {
        let mut asked = restore(id);
        asked["task"]["bytes"] = json!(gb << 30);
        Some(asked)
    };
    let data = File::create(db.server.data.path().join("services/svc_1/data/base")).unwrap();
    data.set_len(50 << 30).unwrap();
    db.tells(asks("w1", 31));
    let why = "this server's disk has too little room for the old data and the restored at once: that takes 82944 MB \
        (31744 MB for the dump and 51200 MB for the data), and 81920 MB is free above what the server keeps free";
    assert_eq!(db.failed("w1"), why);
    db.tells(asks("w2", 30));
    assert!(db.failed("w2").starts_with("the dump did not come from the bucket"), "it fits");
    assert_eq!((held.lock().unwrap().clone(), commands(&db)), (holds(b"old"), 0));
}
