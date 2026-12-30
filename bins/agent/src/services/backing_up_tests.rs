use std::os::unix::fs::{PermissionsExt, symlink};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use weft_contracts::ServiceWorkEnd;
use weft_ports::{CommandOutcome, StoreOperation};
use weft_testkit::traced::traced;

use super::*;
use crate::services::told::tests::PASSWORD;
use crate::services::work::END_CAME;
use crate::services::work::tests::{Backed, ROWS, ends, many_files, work};

const KEY: &str = "made-up-bucket-key";

/// Has each dump of `db` be what `writes` does at its path on the server.
fn dumps_by(db: &Backed, writes: impl Fn(&Path) -> CommandOutcome + Send + Sync + 'static) {
    let dumps = db.server.data.path().join("services/svc_1/dumps");
    db.server.runtime.commands_end(move |_, words| match words {
        [_, file, _] => writes(&dumps.join(Path::new(file).file_name().unwrap())),
        _ => ends(Some(0), ""),
    });
}

#[test]
fn the_whole_dump_is_in_the_bucket_with_the_size_and_digest_that_are_said_and_off_the_disk() {
    let mut db = Backed::up("service-backup");
    let (seen, sees) = (Arc::new(Mutex::new(0)), db.server.data.path().join("services/svc_1/dumps"));
    let mode = Arc::clone(&seen);
    dumps_by(&db, move |path| {
        *mode.lock().unwrap() = std::fs::metadata(&sees).unwrap().permissions().mode() & 0o777;
        std::fs::write(path, ROWS).unwrap();
        ends(Some(0), "")
    });
    db.tells(Some(work("w1")));
    let ServiceWorkEnd::BackedUp { bytes, sha256 } = db.ended("w1") else { panic!("it is backed up") };
    assert_eq!((bytes, sha256.as_str()), (ROWS.len() as u64, sha256_hex(ROWS).as_str()));
    assert_eq!(db.object("w1").as_deref(), Some(ROWS));
    assert_eq!((*seen.lock().unwrap(), db.dumps()), (0o700, 0), "the agent's user's alone, and gone");
    let sending = std::fs::metadata(db.server.data.path().join("services/svc_1/sending")).unwrap();
    assert_eq!(sending.permissions().mode() & 0o777, 0o700);
    let ran = db.server.runtime.commands_run().remove(0).0.join(" ");
    assert!(ran.starts_with("pg_dump --file=/var/lib/weft-dumps/") && ran.ends_with(" neondb"), "{ran}");
    assert!(!ran.contains(KEY) && !ran.contains(PASSWORD), "every user of the server can read it: {ran}");
}

#[test]
fn a_backup_that_fails_says_why_and_leaves_nothing() {
    let mut db = Backed::up("service-backup-fails");
    let own = db.server.data.path().join("agent-token");
    std::fs::write(&own, "the agent's own").unwrap();
    type Writes = Box<dyn Fn(&Path) -> CommandOutcome + Send + Sync>;
    let cases: [(&str, Writes); 6] = [
        (
            "its command exited with code 1. It printed:\nno room",
            Box::new(|path| {
                std::fs::write(path, "half").unwrap();
                ends(Some(1), "no room\n")
            }),
        ),
        ("its command was killed", Box::new(|_| ends(None, ""))),
        (END_CAME, Box::new(|_| CommandOutcome { timed_out: true, ..ends(None, "") })),
        ("its command ended well and wrote no dump", Box::new(|_| ends(Some(0), ""))),
        (
            "what its command wrote is no file",
            Box::new(move |path| {
                symlink(&own, path).unwrap();
                ends(Some(0), "")
            }),
        ),
        (
            "the dump is larger than 5 GB, the most one object may be",
            Box::new(|path| {
                File::create(path).unwrap().set_len(LARGEST + 1).unwrap();
                ends(Some(0), "")
            }),
        ),
    ];
    for (at, (why, writes)) in cases.into_iter().enumerate() {
        let id = format!("w{at}");
        dumps_by(&db, writes);
        db.tells(Some(work(&id)));
        assert_eq!(db.failed(&id), why);
        assert_eq!((db.object(&id), db.dumps()), (None, 0), "{why}");
    }
}

/// What the container left in the dump's place may take long to remove.
#[test]
fn a_backup_has_ended_only_once_its_dump_is_off_the_disk() {
    let mut db = Backed::up("service-backup-slow-to-remove");
    dumps_by(&db, |path| {
        many_files(path);
        ends(Some(0), "")
    });
    db.tells(Some(work("w1")));
    assert_eq!((db.failed("w1").as_str(), db.dumps()), ("what its command wrote is no file", 0));
}

/// No dump goes in a folder that is a file, and none is removed from it.
#[test]
fn a_dump_that_cannot_be_removed_is_warned_about_and_the_end_is_told_all_the_same() {
    let mut db = Backed::up("service-backup-stays");
    let sending = db.server.data.path().join("services/svc_1/sending");
    std::fs::write(&sending, "").unwrap();
    db.tells(Some(work("w1")));
    let why = db.failed("w1");
    assert!(why.starts_with("cannot take the dump to send it: "), "{why}");
    let dump = Dump { written: db.server.data.path().join("none"), sending: sending.join("w1") };
    let ((), lines) = traced(|| drop(dump));
    let said: Vec<_> = lines.iter().map(|line| line.message()).collect();
    assert_eq!(said, ["a dump of a service is still on the disk"]);
}

#[test]
fn a_bucket_that_refuses_is_said_with_the_permission_it_lacks() {
    let mut db = Backed::up("service-backup-refused");
    db.store.deny(StoreOperation::Put);
    db.tells(Some(work("w1")));
    let why =
        "the dump is not in the bucket: the store refused to write: the credentials lack that permission";
    assert_eq!((db.failed("w1").as_str(), db.dumps()), (why, 0));
}

#[test]
fn neither_the_password_nor_the_buckets_key_is_in_what_is_said_or_logged() {
    let mut db = Backed::up("service-backup-secrets");
    dumps_by(&db, |_| ends(Some(1), &format!("{PASSWORD} and {KEY} were refused")));
    db.tells(Some(work("w1")));
    let (why, lines) = traced(|| {
        let why = db.failed("w1");
        // The key goes with the work, and the word on it stays.
        db.tells(None);
        db.looks(2);
        assert_eq!(db.failed("w1"), why);
        why
    });
    assert_eq!(why, "its command exited with code 1. It printed:\n[redacted] and [redacted] were refused");
    assert!(lines.iter().any(|line| line.message() == "a backup of a service failed"), "{lines:?}");
    // The runtime's own words, and not the command's.
    db.server.runtime.cannot_run_services(&format!("no exec with {KEY}"));
    db.tells(Some(work("w2")));
    assert_eq!(db.failed("w2"), "could not run a command in `svc_1`: no exec with [redacted]");
    let lines = format!("{lines:?}");
    assert!(!lines.contains(PASSWORD) && !lines.contains(KEY), "{lines}");
}

/// A dump that fills the disk or grows too large is stopped as it is written, and none is begun on a full one.
#[test]
fn a_dump_is_stopped_once_the_disk_is_under_its_floor_or_it_is_too_large_and_none_begins_there() {
    for fills in [true, false] {
        let mut db = Backed::up("service-backup-floor");
        let stopped = Arc::new(AtomicBool::new(false));
        let (stops, full) = (Arc::clone(&stopped), Arc::clone(&db.full));
        let dumps = db.server.data.path().join("services/svc_1/dumps");
        db.server.runtime.commands_end(move |_, words| {
            if words.len() == 1 {
                stops.store(true, Ordering::SeqCst);
                return ends(Some(0), "");
            }
            let file = File::create(dumps.join(Path::new(&words[1]).file_name().unwrap())).unwrap();
            if fills {
                full.store(true, Ordering::SeqCst);
            } else {
                file.set_len(LARGEST + 1).unwrap();
            }
            while !stops.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            ends(None, "")
        });
        db.tells(Some(work("w1")));
        let why = db.failed("w1");
        assert!(why.contains(if fills { "disk" } else { "larger than 5 GB" }), "{why}");
        assert!(stopped.load(Ordering::SeqCst) && db.dumps() == 0);
        let ran = db.server.runtime.commands_run().len();
        db.tells(Some(work("w2")));
        db.full.store(true, Ordering::SeqCst);
        assert!(db.failed("w2").contains("disk"));
        assert_eq!(db.server.runtime.commands_run().len(), ran, "nothing is begun on a full disk");
    }
}

#[test]
fn what_this_release_cannot_do_is_said_to_have_failed_and_nothing_runs() {
    let mut db = Backed::up("service-backup-unknown");
    let mut asked = work("w1");
    asked["task"] = json!({ "kind": "from_a_newer_release" });
    db.tells(Some(asked));
    assert_eq!(db.failed("w1"), "this release of the agent does not know how to do it");
    assert!(db.server.runtime.commands_run().is_empty());
}
