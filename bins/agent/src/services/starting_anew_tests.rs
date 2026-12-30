//! The restores of `specs/tla/ServiceFolders.tla`, which start a service anew: whatever becomes of one, and wherever the agent
//! dies in it, the service runs on one folder, which is the old or the new, and what is said is which (`OneIsWhole`,
//! `OnOneFolder`, `SaidAsItIs`).

use std::time::Duration;

use serde_json::{Value, json};
use weft_adapter_crypto::sha256_hex;
use weft_contracts::ServiceWorkEnd;
use weft_domain::ObjectKey;
use weft_ports::ObjectStore;
use weft_testkit::block_on;
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::services::running::tests::{DB, tell, told};
use crate::services::work::tests::{Backed, HOUR, ROWS, work};

const IN_ITS_DATA: &str = "/var/lib/postgresql/data/dump.rdb";
const RESTARTED: &str = "the agent on its server started again in the middle of it";

/// The restore `id` of a dump of `ROWS`, which the service reads at `backup_at`.
fn restore_at(id: &str, backup_at: &str) -> Value {
    let mut work = work(id);
    work["task"] = json!({
        "kind": "start_anew", "backup_at": backup_at, "bytes": ROWS.len(), "sha256": sha256_hex(ROWS),
    });
    work
}

fn restore(id: &str) -> Value {
    restore_at(id, IN_ITS_DATA)
}

/// A service that runs on `old`, with the backup that `w1` restores in its bucket.
fn service(name: &str) -> Backed {
    let db = Backed::up(name);
    std::fs::write(at(&db, "data/old"), "old").unwrap();
    let object = ObjectKey::parse(work("w1")["object"].as_str().unwrap()).unwrap();
    block_on(db.store.put(&object, ROWS.to_vec())).unwrap();
    db
}

fn at(db: &Backed, path: &str) -> PathBuf {
    db.server.data.path().join("services/svc_1").join(path)
}

/// The folder it runs on, by its name. The restore's own thread may stop it between the two questions.
fn runs_on(db: &Backed) -> Option<String> {
    let listed = db.agent.apps.runtime().processes().unwrap();
    let runs = listed.contains(&(DB.to_owned(), ProcessStatus::Running));
    let data = db.server.runtime.spec(DB).filter(|_| runs).map(|spec| spec.service.unwrap().data.on_server);
    data.map(|data| data.file_name().unwrap().to_str().unwrap().to_owned())
}

/// Begins `w1` on a service that does not listen as it starts anew, and looks until that is so.
fn waits(db: &mut Backed) {
    waits_with(db, restore("w1"));
}

fn waits_with(db: &mut Backed, work: Value) {
    db.server.runtime.all_listen_but(&[DB]);
    db.tells(Some(work));
    let limit = Limit::of(Duration::from_secs(20));
    while runs_on(db).as_deref() != Some(NEXT) {
        assert!(!limit.is_over(), "it does not start anew");
        db.looks(1);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The agent dies, and the next one finds a service that listens once it runs on its data.
fn restarts(db: &mut Backed, work: Option<Value>) {
    db.next_agent(work);
    db.server.runtime.all_listen_but(&[]);
}

/// It runs on `data` alone, as it did, on the port it had, and holds the old data or the new.
#[track_caller]
fn has(db: &mut Backed, is_new: bool, port: Option<u16>) {
    db.server.runtime.all_listen_but(&[]);
    db.looks(3);
    assert_eq!((at(db, "data/old").exists(), at(db, "data/dump.rdb").exists()), (!is_new, is_new));
    assert!(!at(db, NEXT).exists() && !at(db, BEFORE).exists() && db.dumps() == 0);
    assert!(runs_on(db).is_some_and(|on| on == "data" || is_new));
    assert_eq!(db.server.named(), port);
}

#[test]
fn a_service_starts_anew_from_its_backup_and_the_new_folder_takes_the_place_once_it_listens() {
    let mut db = service("service-anew");
    let port = db.server.named();
    waits(&mut db);
    assert_eq!(std::fs::read(at(&db, "data.next/dump.rdb")).unwrap(), ROWS);
    db.looks(5);
    assert!(at(&db, "data/old").exists(), "it is kept until the service listens");
    assert_eq!((runs_on(&db).as_deref(), db.server.made()), (Some(NEXT), 2), "nothing else starts it");
    assert_eq!(db.server.named(), None, "nobody is sent there yet");
    db.server.runtime.all_listen_but(&[]);
    assert_eq!(db.ended("w1"), ServiceWorkEnd::Restored);
    has(&mut db, true, port);
    assert_eq!(
        (db.server.made(), db.server.runtime.commands_run().len()),
        (2, 0),
        "it ran on, with no command"
    );
    db.server.runtime.exit(DB, Some(1), "crashed");
    db.looks(1);
    db.passes(Duration::from_secs(20));
    db.looks(3);
    assert_eq!((runs_on(&db).as_deref(), db.server.made()), (Some("data"), 3));

    // Another agent, which cannot know whether anybody heard that, neither does it again nor says that it failed.
    db.next_agent(Some(restore("w1")));
    assert_eq!(db.ended("w1"), ServiceWorkEnd::Restored);
    has(&mut db, true, port);
    assert_eq!(db.server.made(), 3);
}

#[test]
fn a_backup_may_be_read_in_the_folder_for_dumps_and_nowhere_out_of_the_two() {
    let mut db = service("service-anew-path");
    for (n, path) in
        ["/etc/passwd", "/var/lib/weft-dumps/a/b", "/var/lib/postgresql/data", "/var/lib/weft-dumps/../x"]
            .into_iter()
            .enumerate()
    {
        let id = format!("path-{n}");
        db.tells(Some(restore_at(&id, path)));
        assert_eq!(db.failed(&id), format!("the service is shown no folder with {path} in it"));
    }
    waits_with(&mut db, restore_at("w1", "/var/lib/weft-dumps/it.snapshot"));
    assert_eq!(std::fs::read(at(&db, "dumps/it.snapshot")).unwrap(), ROWS);
    db.server.runtime.all_listen_but(&[]);
    assert_eq!(db.ended("w1"), ServiceWorkEnd::Restored);
    db.looks(1);
    assert_eq!((db.dumps(), at(&db, "data/old").exists()), (0, false));
}

#[test]
fn one_that_does_not_listen_in_time_runs_again_on_the_data_it_had_and_what_it_printed_is_said() {
    let mut db = service("service-anew-deaf");
    let port = db.server.named();
    waits(&mut db);
    db.server.runtime.print(DB, "the snapshot is of a later version");
    db.passes(HOUR);
    assert_eq!(db.failed("w1"), format!("{END_CAME}. It printed:\nthe snapshot is of a later version"));
    has(&mut db, false, port);
}

#[test]
fn one_that_ends_as_it_starts_anew_runs_again_on_the_data_it_had() {
    let mut db = service("service-anew-ends");
    let port = db.server.named();
    db.server.runtime.die_on_start(1, "wrong signature");
    db.tells(Some(restore("w1")));
    let why = "started anew from the backup, it exited with code 1. It printed:\nwrong signature";
    assert_eq!(db.failed("w1"), why);
    has(&mut db, false, port);
}

#[test]
fn a_backup_that_is_not_the_one_that_was_made_never_stops_the_service() {
    let mut db = service("service-anew-changed");
    let mut changed = restore("w1");
    changed["task"]["sha256"] = json!(sha256_hex(b"another"));
    db.tells(Some(changed));
    assert!(db.failed("w1").starts_with("what the bucket holds is not the dump that was made"));
    assert_eq!((runs_on(&db).as_deref(), db.server.made()), (Some("data"), 1));
}

#[test]
fn an_agent_that_restarts_before_it_listens_has_the_service_run_on_the_data_it_had() {
    for still_asked in [true, false] {
        let mut db = service("service-anew-restarted");
        let port = db.server.named();
        waits(&mut db);
        restarts(&mut db, still_asked.then(|| restore("w1")));
        if still_asked {
            assert_eq!(db.failed("w1"), RESTARTED);
        }
        has(&mut db, false, port);
    }
}

/// `PutsAside` and `TakesThePlace` in the model: right after the first the new folder has not got the place, and after the
/// second it has.
#[test]
fn an_agent_that_dies_between_the_two_steps_leaves_the_next_one_a_whole_folder_and_its_name() {
    for took in [false, true] {
        let mut db = service("service-anew-between");
        let port = db.server.named();
        waits(&mut db);
        std::fs::rename(at(&db, "data"), at(&db, BEFORE)).unwrap();
        if took {
            std::fs::rename(at(&db, NEXT), at(&db, "data")).unwrap();
        }
        restarts(&mut db, Some(restore("w1")));
        if took {
            assert_eq!(db.ended("w1"), ServiceWorkEnd::Restored);
        } else {
            assert_eq!(db.failed("w1"), RESTARTED);
        }
        has(&mut db, took, port);
    }
}

/// `ServiceOpsAnewMC.must-fail-removes.cfg`: where the second step cannot be done, the old folder is there yet.
#[test]
fn the_old_folder_is_put_aside_and_not_removed_before_the_new_one_has_its_place() {
    let db = service("service-anew-aside");
    let folder = &db.running.folder;
    assert!(folder.takes_the_place().is_err(), "there is no new one");
    assert!(at(&db, "data.before/old").exists() && !at(&db, "data").exists());
    folder.settled("w1", || Ok(())).unwrap();
    assert!(at(&db, "data/old").exists() && folder.is_settled() && folder.took("w1") == Ok(false));
}

#[test]
fn while_the_service_cannot_be_stopped_nothing_starts_it_and_no_end_is_said() {
    let mut db = service("service-anew-stuck");
    let port = db.server.named();
    waits(&mut db);
    db.server.runtime.cannot_stop(Some("the runtime does not answer"));
    restarts(&mut db, Some(restore("w1")));
    db.looks(3);
    assert_eq!((runs_on(&db).as_deref(), db.server.made()), (Some(NEXT), 2));
    assert!(at(&db, NEXT).exists() && at(&db, "data/old").exists());
    db.server.runtime.cannot_stop(None);
    db.passes(Duration::from_secs(20));
    assert_eq!(db.failed("w1"), RESTARTED);
    has(&mut db, false, port);
}

/// It is stopped, and settled once it is named again.
#[test]
fn a_service_that_is_not_to_run_any_more_keeps_the_data_it_had() {
    let mut db = service("service-anew-unnamed");
    let port = db.server.named();
    waits(&mut db);
    tell(&db.agent, &json!([]));
    while db.running.step(Instant::now) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!((runs_on(&db), at(&db, "data/old").exists()), (None, true));
    tell(&db.agent, &json!([told(DB, &json!({}))]));
    db.next_agent(None);
    has(&mut db, false, port);
}
