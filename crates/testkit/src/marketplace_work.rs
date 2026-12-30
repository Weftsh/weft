//! The `MarketplaceStore` contract for backups and restores (`specs/tla/ServiceOps.tla`):
//! `weft_testkit::marketplace_work_contract!((store, guard))`.

use std::time::Duration;

use weft_domain::marketplace::{
    BackupRecord, BackupState, Dump, MAX_BACKUPS_KEPT, MAX_FAILURES_KEPT, NewWork, ServiceChange,
    ServiceStatus, Sha256Hex, WORK_LASTS, WorkEnd,
};
use weft_domain::{BackupId, BucketPlace, ServiceWorkId, Timestamp};
use weft_ports::{Deletes, MarketplaceStore, MarketplaceStoreError};

use crate::marketplace_store::{name, service, starts, team};
use crate::server_store::server;

pub(crate) fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

pub(crate) fn work(id: &str) -> ServiceWorkId {
    ServiceWorkId::parse(id).unwrap()
}

pub(crate) fn bak(id: &str) -> BackupId {
    BackupId::parse(id).unwrap()
}

pub(crate) fn dumped() -> WorkEnd {
    WorkEnd::BackedUp(Dump { bytes: 9, sha256: Sha256Hex::parse(&"a".repeat(64)).unwrap() })
}

/// A backup of `team_a`'s `service_name` (`service_id`), begun at `ms`.
pub(crate) fn backup(id: &str, (service_id, service_name): (&str, &str), ms: u64) -> BackupRecord {
    let of = service("team_a", service_name, service_id);
    BackupRecord {
        id: bak(id),
        service: of.id,
        service_name: of.name,
        template: of.template,
        team: of.team,
        place: BucketPlace::parse("https://s3.example.com", "auto", "backups", Some("weft")).unwrap(),
        object_key: format!("{id}.dump"),
        state: BackupState::Pending,
        created_at: at(ms),
        scheduled: false,
    }
}

pub(crate) const DB: (&str, &str) = ("svc_a", "shop-db");

/// `team_a`'s `shop-db`, running.
pub(crate) async fn running(store: &impl MarketplaceStore) {
    store.create(service("team_a", DB.1, DB.0)).await.unwrap();
    starts(store, DB.0).await;
}

async fn ids(store: &impl MarketplaceStore) -> Vec<String> {
    let of = service("team_a", DB.1, DB.0);
    store.backups(&of.team, &of.id).await.unwrap().iter().map(|record| record.id.to_string()).collect()
}

/// Backs `of` up at `ms`, and ends it as `end` says.
async fn back_up(store: &impl MarketplaceStore, id: &str, of: (&str, &str), ms: u64, end: WorkEnd) {
    let (ours, db, id_of) = (team("team_a"), name(of.1), work(&format!("wrk_{id}")));
    let make = NewWork::Backup(Box::new(backup(id, of, ms)));
    store.begin(&ours, &db, id_of.clone(), make, at(ms)).await.unwrap().unwrap();
    store.finish(&ours, &db, &id_of, end, at(ms)).await.unwrap().unwrap();
}

pub async fn one_backup_or_restore_is_in_hand_at_a_time(store: &impl MarketplaceStore) {
    running(store).await;
    let (ours, db) = (team("team_a"), name(DB.1));
    let first = NewWork::Backup(Box::new(backup("bak_1", DB, 1)));
    let begun = store.begin(&ours, &db, work("wrk_1"), first, at(1)).await.unwrap().unwrap();
    assert_eq!(begun.status, ServiceStatus::BackingUp);
    for second in [NewWork::Backup(Box::new(backup("bak_2", DB, 2))), NewWork::Restore(bak("bak_1"))] {
        let refused = store.begin(&ours, &db, work("wrk_2"), second, at(2)).await;
        assert_eq!(refused, Err(MarketplaceStoreError::NotNow(ServiceStatus::BackingUp)));
    }
    assert_eq!(ids(store).await, ["bak_1"], "a refused backup leaves no record");
    assert_eq!(store.find(&ours, &db).await.unwrap(), Some(begun));

    let theirs = NewWork::Backup(Box::new(backup("bak_3", DB, 3)));
    assert_eq!(store.begin(&team("team_b"), &db, work("wrk_3"), theirs, at(3)).await, Ok(None));
    assert_eq!(store.finish(&team("team_b"), &db, &work("wrk_1"), dumped(), at(3)).await, Ok(None));
    assert_eq!(ids(store).await, ["bak_1"]);
}

pub async fn a_backups_record_ends_with_its_work_and_a_late_word_changes_nothing(
    store: &impl MarketplaceStore,
) {
    running(store).await;
    let (ours, db) = (team("team_a"), name(DB.1));
    back_up(store, "bak_1", DB, 5, dumped()).await;
    let WorkEnd::BackedUp(dump) = dumped() else { unreachable!() };
    let complete =
        BackupRecord { state: BackupState::Complete { dump, at: at(5) }, ..backup("bak_1", DB, 5) };
    assert_eq!(store.find_backup(&ours, &bak("bak_1")).await.unwrap(), Some(complete.clone()));
    assert_eq!(store.find_backup(&team("team_b"), &bak("bak_1")).await.unwrap(), None);

    let restore = NewWork::Restore(bak("bak_1"));
    let restoring = store.begin(&ours, &db, work("wrk_2"), restore, at(6)).await.unwrap();
    let late = WorkEnd::Failed("said again".into());
    assert_eq!(store.finish(&ours, &db, &work("wrk_bak_1"), late, at(7)).await, Ok(None));
    assert_eq!(store.find(&ours, &db).await.unwrap(), restoring);
    assert_eq!(store.backups(&ours, &complete.service).await.unwrap(), [complete]);
    store.finish(&ours, &db, &work("wrk_2"), WorkEnd::Restored, at(8)).await.unwrap().unwrap();
    assert_eq!(store.find(&ours, &db).await.unwrap().unwrap().status, ServiceStatus::Running);
}

/// Restored into, it would run with no port, and failed again it would pass for one that never ran.
pub async fn a_service_that_failed_to_start_is_not_restored_into(store: &impl MarketplaceStore) {
    let (ours, db) = (team("team_a"), name(DB.1));
    let new = service("team_a", DB.1, DB.0);
    store.create(new.clone()).await.unwrap();
    let failed = ServiceChange::Failed("no such image".into());
    let failed = store.change(&ours, &new.id, &server("srv_1"), failed).await.unwrap();
    let refused = store.begin(&ours, &db, work("wrk_1"), NewWork::Restore(bak("bak_1")), at(1)).await;
    assert_eq!(refused, Err(MarketplaceStoreError::NotNow(ServiceStatus::Failed)));
    assert_eq!(store.find(&ours, &db).await.unwrap(), failed);
}

pub async fn work_past_its_end_is_over_when_the_next_begins(store: &impl MarketplaceStore) {
    running(store).await;
    let (ours, db) = (team("team_a"), name(DB.1));
    let dead = NewWork::Backup(Box::new(backup("bak_1", DB, 1)));
    store.begin(&ours, &db, work("wrk_1"), dead, at(1)).await.unwrap().unwrap();
    let over = at(1).plus(WORK_LASTS);
    let next = NewWork::Backup(Box::new(BackupRecord { created_at: over, ..backup("bak_2", DB, 1) }));
    let early = over.minus(Duration::from_millis(1));
    assert!(store.begin(&ours, &db, work("wrk_2"), next.clone(), early).await.is_err());
    store.begin(&ours, &db, work("wrk_2"), next, over).await.unwrap().unwrap();
    let records = store.backups(&ours, &service("team_a", DB.1, DB.0).id).await.unwrap();
    let states: Vec<&str> = records.iter().map(|record| record.state.as_str()).collect();
    assert_eq!(states, ["pending", "failed"]);
    assert_eq!(store.finish(&ours, &db, &work("wrk_1"), dumped(), over).await, Ok(None));
}

pub async fn keeps_the_newest_dumps_whatever_failed_since(store: &impl MarketplaceStore) {
    running(store).await;
    let dumps = u64::try_from(MAX_BACKUPS_KEPT).unwrap() + 1;
    for n in 1..=dumps {
        back_up(store, &format!("bak_{n}"), DB, n, dumped()).await;
    }
    let failures = u64::try_from(MAX_FAILURES_KEPT).unwrap() + 1;
    for n in 1..=failures {
        back_up(store, &format!("bak_no_{n}"), DB, dumps + n, WorkEnd::Failed("no bucket".into())).await;
    }
    let kept = ids(store).await;
    assert_eq!(kept.len(), MAX_BACKUPS_KEPT + MAX_FAILURES_KEPT);
    assert_eq!(kept.first(), Some(&format!("bak_no_{failures}")));
    assert_eq!(
        kept.last().map(String::as_str),
        Some("bak_2"),
        "the oldest dump, and no newer one, is forgotten"
    );
}

pub async fn a_deleted_services_dumps_stay_its_teams(store: &impl MarketplaceStore) {
    running(store).await;
    let (ours, db, neon) = (team("team_a"), name(DB.1), service("team_a", DB.1, DB.0).template);
    back_up(store, "bak_1", DB, 1, dumped()).await;
    back_up(store, "bak_no", DB, 2, WorkEnd::Failed("no bucket".into())).await;
    let unfinished = NewWork::Backup(Box::new(backup("bak_2", DB, 3)));
    store.begin(&ours, &db, work("wrk_2"), unfinished, at(3)).await.unwrap().unwrap();
    assert_eq!(store.backups_of_deleted(&ours, &neon).await.unwrap(), [], "it is there still");

    store.delete(&ours, &db, Deletes::Any).await.unwrap().unwrap();
    let left = store.backups_of_deleted(&ours, &neon).await.unwrap();
    assert_eq!(left.iter().map(|record| record.id.as_str()).collect::<Vec<_>>(), ["bak_1"]);
    assert_eq!(store.find_backup(&ours, &bak("bak_1")).await.unwrap().as_ref(), left.first());
    assert_eq!(store.backups_of_deleted(&team("team_b"), &neon).await.unwrap(), []);
    let other = weft_domain::marketplace::TemplateId::parse("redis").unwrap();
    assert_eq!(store.backups_of_deleted(&ours, &other).await.unwrap(), []);
}

#[macro_export]
macro_rules! marketplace_work_contract {
    (async $make:expr, $run:path) => {
        mod marketplace_work_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(marketplace_work; async $make, $run;
                one_backup_or_restore_is_in_hand_at_a_time,
                a_backups_record_ends_with_its_work_and_a_late_word_changes_nothing,
                a_service_that_failed_to_start_is_not_restored_into,
                work_past_its_end_is_over_when_the_next_begins,
                keeps_the_newest_dumps_whatever_failed_since, a_deleted_services_dumps_stay_its_teams);
        }
    };
    ($make:expr) => {
        mod marketplace_work_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(marketplace_work; sync $make;
                one_backup_or_restore_is_in_hand_at_a_time,
                a_backups_record_ends_with_its_work_and_a_late_word_changes_nothing,
                a_service_that_failed_to_start_is_not_restored_into,
                work_past_its_end_is_over_when_the_next_begins,
                keeps_the_newest_dumps_whatever_failed_since, a_deleted_services_dumps_stay_its_teams);
        }
    };
}
