//! The `ScheduledBackups` contract (`specs/tla/ServiceOps.tla`):
//! `weft_testkit::marketplace_schedule_contract!(((store, activity), guard))`, the services and the activity log of one store.

use std::time::Duration;

use weft_domain::marketplace::{
    BackupKey, MarketplaceBackupConfig, NEVER, NewWork, ServiceStatus, WORK_LASTS, WorkEnd,
};
use weft_domain::{Activity, BucketPlace, CronSchedule, Timestamp};
use weft_ports::{ActivityStore, Finished, MarketplaceStoreError, ScheduledBackups};

use crate::marketplace_store::{name, service, starts, team};
use crate::marketplace_work::{DB, at, backup, bak, dumped, running, work};

const MINUTE: u64 = 60_000;

/// So many minutes and seven seconds after the epoch: a look comes when it comes.
fn minute(n: u64) -> Timestamp {
    at(n * MINUTE + 7_000)
}

/// `shop-db`'s backups, on `schedule`, given at `at`.
async fn scheduled(store: &impl ScheduledBackups, schedule: &str, at: Timestamp) {
    let of = service("team_a", DB.1, DB.0);
    let config = MarketplaceBackupConfig {
        service: of.id,
        team: of.team,
        place: BucketPlace::parse("https://s3.example.com", "auto", "backups", Some("weft")).unwrap(),
        key: BackupKey::Own { access_key: "AKIAEXAMPLE".into(), sealed_secret: vec![1] },
        schedule: (!schedule.is_empty()).then(|| CronSchedule::parse(schedule).unwrap()),
        connected_at: at,
    };
    store.set_backup_config(config).await.unwrap();
}

/// A turn at `now` for the work `wrk_<id>` and the backup `bak_<id>`, and whether it began them.
async fn turn(store: &impl ScheduledBackups, id: &str, now: Timestamp) -> bool {
    let ids = (work(&format!("wrk_{id}")), bak(&format!("bak_{id}")));
    let begun = store.take_turn(&team("team_a"), &name(DB.1), ids, now).await.unwrap();
    if let Some(record) = &begun {
        assert_eq!((record.id.as_str(), record.scheduled), (format!("bak_{id}").as_str(), true));
        assert_eq!(record.created_at, now);
        let kept = store.find_backup(&record.team, &record.id).await.unwrap();
        assert_eq!(kept.as_ref(), Some(record), "it is in the list like any other");
    }
    begun.is_some()
}

/// A look at `now`: whether the service is due, and whether its turn then begins a backup.
async fn look(store: &impl ScheduledBackups, id: &str, now: Timestamp) -> &'static str {
    let due = store.due(now).await.unwrap();
    assert!(due.is_empty() || due == [(team("team_a"), name(DB.1))], "{due:?}");
    match (due.is_empty(), turn(store, id, now).await) {
        (true, false) => "not due",
        (false, false) => "passed over",
        (false, true) => "begun",
        (true, true) => "begun, and not due",
    }
}

async fn ends(store: &impl ScheduledBackups, id: &str, end: WorkEnd, now: Timestamp) {
    let ended = store.finish(&team("team_a"), &name(DB.1), &work(&format!("wrk_{id}")), end, now).await;
    let ended = ended.unwrap();
    let runs = |of: &Finished| matches!(of, Finished::There(of) if of.status == ServiceStatus::Running);
    assert!(ended.as_ref().is_some_and(runs), "{ended:?}");
}

async fn log(activity: &impl ActivityStore) -> Vec<Activity> {
    activity.recent(&team("team_a"), 10).await.unwrap()
}

/// `ServiceOpsScheduleMC.must-fail-unmarked.cfg`: the first backup is over within the minute, and a second look, which read that the
/// service is due before the first took its turn, comes after.
pub async fn a_minute_begins_one_backup_whoever_looks<S: ScheduledBackups, A>((store, _): &(S, A)) {
    running(store).await;
    scheduled(store, "*/5 * * * *", minute(1)).await;
    assert_eq!(look(store, "early", minute(4)).await, "not due");
    assert_eq!(look(store, "1", minute(5)).await, "begun");
    ends(store, "1", dumped(), minute(5)).await;
    assert!(!turn(store, "2", minute(5)).await, "another control plane's late turn");
    assert_eq!(look(store, "2", minute(9)).await, "not due");
    assert_eq!(look(store, "2", minute(10)).await, "begun");
}

pub async fn minutes_nobody_looked_in_come_to_one_backup<S: ScheduledBackups, A>((store, _): &(S, A)) {
    running(store).await;
    scheduled(store, "*/5 * * * *", minute(1)).await;
    assert_eq!(look(store, "1", minute(23)).await, "begun");
    ends(store, "1", dumped(), minute(23)).await;
    assert_eq!(look(store, "2", minute(24)).await, "not due");
    assert_eq!(look(store, "2", minute(25)).await, "begun");
}

/// A service that does not run, one a person is backing up, and a person who asks as the schedule's is in hand.
pub async fn a_minute_the_service_cannot_be_backed_up_in_is_passed_over<S: ScheduledBackups, A>(
    (store, _): &(S, A),
) {
    let (ours, db) = (team("team_a"), name(DB.1));
    store.create(service("team_a", DB.1, DB.0)).await.unwrap();
    scheduled(store, "*/5 * * * *", minute(1)).await;
    assert_eq!(look(store, "1", minute(5)).await, "passed over");
    assert_eq!(look(store, "1", minute(9)).await, "not due");

    starts(store, DB.0).await;
    let asked = NewWork::Backup(Box::new(backup("bak_asked", DB, 1)));
    store.begin(&ours, &db, work("wrk_asked"), asked.clone(), minute(10)).await.unwrap().unwrap();
    assert_eq!(look(store, "2", minute(10)).await, "passed over");
    ends(store, "asked", dumped(), minute(11)).await;
    assert_eq!(look(store, "3", minute(14)).await, "not due");
    assert_eq!(look(store, "3", minute(15)).await, "begun", "the next is tried as usual");
    let refused = store.begin(&ours, &db, work("wrk_asked"), asked, minute(15)).await;
    assert_eq!(refused, Err(MarketplaceStoreError::NotNow(ServiceStatus::BackingUp)));
}

pub async fn a_changed_schedule_counts_from_the_change<S: ScheduledBackups, A>((store, _): &(S, A)) {
    running(store).await;
    scheduled(store, "5 * * * *", minute(1)).await;
    scheduled(store, "5 * * * *", minute(6)).await;
    assert_eq!(look(store, "1", minute(6)).await, "begun", "the same again: what was due is due still");
    ends(store, "1", dumped(), minute(6)).await;
    scheduled(store, "0-7 * * * *", minute(7)).await;
    assert_eq!(look(store, "2", minute(59)).await, "not due");
    assert_eq!(look(store, "2", minute(60)).await, "begun");
}

pub async fn a_service_with_no_schedule_is_never_due<S: ScheduledBackups, A>((store, _): &(S, A)) {
    running(store).await;
    let last = NEVER.minus(Duration::from_millis(1));
    assert_eq!(look(store, "1", last).await, "not due", "no bucket either");
    // Taken away, and one that names no day there is.
    for none in ["", "0 0 31 2 *"] {
        scheduled(store, "* * * * *", minute(1)).await;
        scheduled(store, none, minute(2)).await;
        assert_eq!(look(store, "1", last).await, "not due", "{none:?}");
    }
    scheduled(store, "* * * * *", minute(1)).await;
    let of = service("team_a", DB.1, DB.0);
    assert!(store.clear_backup_config(&of.team, &of.id).await.unwrap());
    assert_eq!(look(store, "1", minute(70)).await, "not due");
}

pub async fn a_scheduled_backup_that_fails_is_told_once<S: ScheduledBackups, A: ActivityStore>(
    (store, activity): &(S, A),
) {
    running(store).await;
    scheduled(store, "*/5 * * * *", minute(1)).await;
    assert!(turn(store, "1", minute(5)).await);
    let no_bucket = || WorkEnd::Failed("no such bucket".into());
    ends(store, "1", no_bucket(), minute(6)).await;
    let again = store.finish(&team("team_a"), &name(DB.1), &work("wrk_1"), no_bucket(), minute(6)).await;
    assert_eq!(again, Ok(None));
    let told = log(activity).await;
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].what.contains("shop-db") && told[0].why.contains("no such bucket"), "{told:?}");
    assert_eq!((told[0].done, told[0].at), (false, minute(6)));

    assert!(turn(store, "2", minute(10)).await);
    ends(store, "2", dumped(), minute(11)).await;
    let asked = NewWork::Backup(Box::new(backup("bak_asked", DB, 1)));
    store.begin(&team("team_a"), &name(DB.1), work("wrk_asked"), asked, minute(12)).await.unwrap().unwrap();
    ends(store, "asked", no_bucket(), minute(12)).await;
    assert_eq!(log(activity).await, told, "neither one that ended well nor one a person asked for");
}

/// Its server says nothing: the next look ends it, and so does whoever asks for the next.
pub async fn a_scheduled_backup_nobody_hears_of_is_told_once<S: ScheduledBackups, A: ActivityStore>(
    (store, activity): &(S, A),
) {
    running(store).await;
    scheduled(store, "0 0 1 1 *", minute(1)).await;
    let year = 365 * 24 * 60;
    let over = |n: u64| minute(n * year).plus(WORK_LASTS);
    assert_eq!(look(store, "1", minute(year)).await, "begun");
    assert_eq!(look(store, "2", over(1).minus(Duration::from_millis(1))).await, "not due");
    assert_eq!(look(store, "2", over(1)).await, "passed over", "nothing is due but its end");
    assert_eq!(look(store, "2", over(1)).await, "not due");
    assert_eq!(log(activity).await.len(), 1);

    assert_eq!(look(store, "4", minute(2 * year)).await, "begun");
    let asked = NewWork::Backup(Box::new(backup("bak_asked", DB, 1)));
    store.begin(&team("team_a"), &name(DB.1), work("wrk_asked"), asked, over(2)).await.unwrap().unwrap();
    let told = log(activity).await;
    assert!(told.len() == 2 && told[0].why.contains("bak_4"), "{told:?}");
}

#[macro_export]
macro_rules! marketplace_schedule_contract {
    (async $make:expr, $run:path) => {
        mod marketplace_schedule_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__marketplace_schedule_cases!(async $make, $run);
        }
    };
    ($make:expr) => {
        mod marketplace_schedule_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__marketplace_schedule_cases!(sync $make);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __marketplace_schedule_cases {
    ($($how:tt)+) => {
        $crate::__contract_cases!(marketplace_schedule; $($how)+;
            a_minute_begins_one_backup_whoever_looks,
            minutes_nobody_looked_in_come_to_one_backup,
            a_minute_the_service_cannot_be_backed_up_in_is_passed_over,
            a_changed_schedule_counts_from_the_change,
            a_service_with_no_schedule_is_never_due,
            a_scheduled_backup_that_fails_is_told_once,
            a_scheduled_backup_nobody_hears_of_is_told_once);
    };
}
