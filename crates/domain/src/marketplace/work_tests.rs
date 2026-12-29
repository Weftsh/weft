use std::collections::BTreeSet;

use super::super::{MarketplaceName, Sha256Hex, TRANSITIONS, TemplateId, to_forget};
use super::*;
use crate::BucketPlace;
use crate::ids::{ServiceId, TeamId};

const SPEC: &str = include_str!("../../../../specs/tla/ServiceOps.tla");

/// Steps in the model, `<<from, event, to>>`, one a line.
fn steps_in_the_model() -> BTreeSet<Vec<String>> {
    let table =
        SPEC.split("\\* BEGIN TRANSITIONS").nth(1).unwrap().split("\\* END TRANSITIONS").next().unwrap();
    let step = |line: &str| line.split('"').skip(1).step_by(2).map(str::to_owned).collect();
    table.lines().filter(|line| line.contains("<<")).map(step).collect()
}

#[test]
fn a_service_takes_the_steps_the_model_does() {
    let step = |(from, on, to): &(ServiceStatus, ServiceEvent, ServiceStatus)| {
        vec![from.as_str().to_owned(), on.as_str().to_owned(), to.as_str().to_owned()]
    };
    let code: BTreeSet<Vec<String>> = TRANSITIONS.iter().map(step).collect();
    assert_eq!(code.len(), TRANSITIONS.len(), "a step is there twice");
    assert_eq!(code, steps_in_the_model(), "status.rs on the left, ServiceOps.tla on the right");
}

pub(in crate::marketplace) fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

pub(in crate::marketplace) fn work(id: &str) -> ServiceWorkId {
    ServiceWorkId::parse(id).unwrap()
}

pub(in crate::marketplace) fn dump() -> Dump {
    Dump { bytes: 9, sha256: Sha256Hex::parse(&"a".repeat(64)).unwrap() }
}

pub(in crate::marketplace) fn service(status: ServiceStatus) -> MarketplaceService {
    MarketplaceService {
        id: ServiceId::parse("svc_1").unwrap(),
        team: TeamId::parse("team_a").unwrap(),
        name: MarketplaceName::parse("shop-db").unwrap(),
        template: TemplateId::parse("neon").unwrap(),
        status,
        server: None,
        image: None,
        memory_mb: None,
        port: None,
        work: None,
        sealed_password: vec![1],
        links: Default::default(),
        created_at: at(0),
        detail: None,
    }
}

pub(in crate::marketplace) fn place(bucket: &str) -> BucketPlace {
    BucketPlace::parse("https://s3.example.com", "auto", bucket, Some("weft")).unwrap()
}

pub(in crate::marketplace) fn record(id: &str, state: BackupState) -> BackupRecord {
    let of = service(ServiceStatus::Running);
    BackupRecord {
        id: BackupId::parse(id).unwrap(),
        service: of.id,
        service_name: of.name,
        template: of.template,
        team: of.team,
        place: place("backups"),
        object_key: format!("{id}.dump"),
        state,
        created_at: at(0),
        scheduled: false,
    }
}

fn backup(id: &str) -> NewWork {
    NewWork::Backup(Box::new(record(id, BackupState::Pending)))
}

fn restore() -> NewWork {
    NewWork::Restore(BackupId::parse("bak_1").unwrap())
}

#[test]
fn one_backup_or_restore_runs_at_a_time() {
    for first in [backup("bak_1"), restore()] {
        let mut db = service(ServiceStatus::Running);
        db.begin(work("wrk_1"), &first, at(0)).unwrap();
        let begun = db.clone();
        for second in [backup("bak_2"), restore()] {
            assert_eq!(db.begin(work("wrk_2"), &second, at(1)), Err(begun.status));
            assert_eq!(db, begun, "a refusal changes nothing");
        }
    }
}

#[test]
fn a_service_half_restored_is_only_restored_again_never_backed_up() {
    let mut db = service(ServiceStatus::Running);
    db.begin(work("wrk_1"), &restore(), at(0)).unwrap();
    assert_eq!(db.finish(&work("wrk_1"), WorkEnd::Failed("no such object".into()), at(5)), Some(None));
    assert_eq!((db.status, db.detail.as_deref()), (ServiceStatus::Failed, Some("no such object")));
    assert_eq!(db.begin(work("wrk_2"), &backup("bak_2"), at(6)), Err(ServiceStatus::Failed));
    db.begin(work("wrk_3"), &restore(), at(6)).unwrap();
    assert_eq!(db.finish(&work("wrk_3"), WorkEnd::Restored, at(9)), Some(None));
    assert_eq!((db.status, db.detail, db.work), (ServiceStatus::Running, None, None));
}

#[test]
fn a_word_on_work_not_in_hand_changes_nothing() {
    let mut db = service(ServiceStatus::Running);
    db.begin(work("wrk_1"), &backup("bak_1"), at(0)).unwrap();
    let ended = db.finish(&work("wrk_1"), WorkEnd::BackedUp(dump()), at(5));
    let complete = BackupState::Complete { dump: dump(), at: at(5) };
    assert_eq!(ended, Some(Some((BackupId::parse("bak_1").unwrap(), complete))));
    db.begin(work("wrk_2"), &restore(), at(6)).unwrap();
    let restoring = db.clone();
    assert_eq!(db.finish(&work("wrk_1"), WorkEnd::BackedUp(dump()), at(7)), None, "said twice");
    assert_eq!(
        db.finish(&work("wrk_2"), WorkEnd::BackedUp(dump()), at(7)),
        None,
        "a restore makes no backup"
    );
    assert_eq!(db, restoring);
}

#[test]
fn work_past_its_end_is_over_and_what_its_server_says_then_is_late() {
    let end = u64::try_from(WORK_LASTS.as_millis()).unwrap();
    let mut db = service(ServiceStatus::Running);
    db.begin(work("wrk_1"), &backup("bak_1"), at(0)).unwrap();
    assert_eq!(db.settle(at(end - 1)), None);
    assert_eq!(db.status, ServiceStatus::BackingUp);
    let failed = BackupState::Failed { why: TOO_LONG.into(), at: at(end) };
    assert_eq!(db.settle(at(end)), Some((BackupId::parse("bak_1").unwrap(), failed)));
    assert_eq!(db.status, ServiceStatus::Running, "a backup leaves it as it was");
    assert_eq!(db.finish(&work("wrk_1"), WorkEnd::BackedUp(dump()), at(end + 1)), None);

    db.begin(work("wrk_2"), &restore(), at(end)).unwrap();
    assert_eq!(db.settle(at(3 * end)), None, "no backup's record ends with a restore");
    assert_eq!((db.status, db.detail.as_deref()), (ServiceStatus::Failed, Some(TOO_LONG)));
}

#[test]
fn a_dump_is_forgotten_for_a_newer_dump_alone() {
    let complete = || BackupState::Complete { dump: dump(), at: at(1) };
    let failed = || BackupState::Failed { why: "no".into(), at: at(1) };
    let mut records = vec![record("bak_now", BackupState::Pending)];
    records.extend((0..4).map(|n| record(&format!("bak_failed_{n}"), failed())));
    records.extend((0..3).map(|n| record(&format!("bak_{n}"), complete())));
    let forgotten: Vec<String> = to_forget(&records, 2, 3).iter().map(ToString::to_string).collect();
    assert_eq!(forgotten, ["bak_2", "bak_failed_3"]);
}

#[test]
fn a_backup_goes_into_a_service_of_its_kind_whose_bucket_holds_it() {
    let (neon, other) = (TemplateId::parse("neon").unwrap(), TemplateId::parse("redis").unwrap());
    let whole = record("bak_1", BackupState::Complete { dump: dump(), at: at(1) });
    assert_eq!(whole.restores_into(&neon, &place("backups")), Ok(()));
    let refused = |backup: &BackupRecord, template, bucket| {
        backup.restores_into(template, &place(bucket)).unwrap_err().to_string()
    };
    assert!(refused(&whole, &other, "backups").contains("a backup of neon"));
    assert!(refused(&whole, &neon, "elsewhere").contains("the bucket backups at https://s3.example.com"));
    let pending = record("bak_2", BackupState::Pending);
    assert!(refused(&pending, &neon, "backups").contains("it is pending"));
}
