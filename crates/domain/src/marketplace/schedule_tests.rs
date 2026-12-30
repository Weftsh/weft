use super::super::work::tests::{at, dump, place, record, service, work};
use super::super::{BackupKey, ServiceStatus};
use super::*;

/// 2026-12-29 00:00 UTC.
const MIDNIGHT: u64 = 1_798_502_400_000;
const HOUR: u64 = 3_600_000;

fn cron(schedule: &str) -> CronSchedule {
    CronSchedule::parse(schedule).unwrap()
}

fn config(schedule: Option<&str>, connected_at: Timestamp) -> MarketplaceBackupConfig {
    let of = service(ServiceStatus::Running);
    MarketplaceBackupConfig {
        service: of.id,
        team: of.team,
        place: place("backups"),
        key: BackupKey::Own { access_key: "AKIAEXAMPLE".into(), sealed_secret: vec![1] },
        schedule: schedule.map(cron),
        connected_at,
    }
}

fn ids(n: u32) -> (ServiceWorkId, BackupId) {
    (work(&format!("wrk_{n}")), BackupId::parse(&format!("bak_{n}")).unwrap())
}

#[test]
fn a_schedule_is_next_due_past_the_minute_it_counts_from() {
    let three = at(MIDNIGHT + 3 * HOUR);
    assert_eq!(next_due(&cron("0 3 * * *"), at(MIDNIGHT)), three);
    assert_eq!(next_due(&cron("0 3 * * *"), at(three.as_millis() - 1)), three);
    for within in [0, 59_999] {
        let next = next_due(&cron("0 3 * * *"), at(three.as_millis() + within));
        assert_eq!(next.as_millis(), three.as_millis() + 24 * HOUR);
    }
    assert_eq!(next_due(&cron("0 0 29 2 *"), at(MIDNIGHT)).iso8601(), "2028-02-29T00:00:00.000Z");
    assert_eq!(next_due(&cron("0 0 31 2 *"), at(MIDNIGHT)), NEVER, "no such day");
}

#[test]
fn a_turn_backs_up_what_is_due_and_moves_on_past_all_that_was_missed() {
    let (three, config) = (at(MIDNIGHT + 3 * HOUR), config(Some("0 3 * * *"), at(MIDNIGHT)));
    let mut db = service(ServiceStatus::Running);
    let early = at(three.as_millis() - 1);
    assert_eq!(db.take_turn(&config, Some(three), ids(1), early), Some((three, None)));
    assert_eq!(db.status, ServiceStatus::Running);

    // Three days late.
    let late = at(three.as_millis() + 72 * HOUR + 5);
    let (next, begun) = db.take_turn(&config, Some(three), ids(1), late).unwrap();
    let begun = begun.unwrap();
    assert_eq!(next.as_millis(), three.as_millis() + 96 * HOUR);
    assert_eq!((begun.id.as_str(), begun.created_at, begun.scheduled), ("bak_1", late, true));
    assert_eq!(begun.object_key, "marketplace/team_a/shop-db/bak_1.dump");
    assert!(crate::ObjectKey::parse(&begun.object_key).is_ok(), "a server sends its dump there");
    assert_eq!((db.status, db.work.unwrap().backup), (ServiceStatus::BackingUp, begun.id));
}

/// As a schedule the release before wrote has no word of when it is due.
#[test]
fn a_schedule_nobody_has_said_the_time_of_counts_from_when_it_was_given() {
    let (three, config) = (at(MIDNIGHT + 3 * HOUR), config(Some("0 3 * * *"), at(MIDNIGHT)));
    let mut db = service(ServiceStatus::Running);
    assert_eq!(db.take_turn(&config, None, ids(1), at(MIDNIGHT + HOUR)), Some((three, None)));
    assert!(db.take_turn(&config, None, ids(1), three).unwrap().1.is_some());
}

#[test]
fn a_turn_passes_over_a_service_that_cannot_be_backed_up_now() {
    let config = config(Some("* * * * *"), at(0));
    use ServiceStatus::{Failed, Provisioning, Restoring, Stopped};
    for status in [Provisioning, ServiceStatus::BackingUp, Restoring, Failed, Stopped] {
        let mut db = service(status);
        let as_it_was = db.clone();
        assert_eq!(db.take_turn(&config, Some(at(60_000)), ids(1), at(60_000)), Some((at(120_000), None)));
        assert_eq!(db, as_it_was, "{status}");
    }
    let mut db = service(ServiceStatus::Running);
    assert_eq!(db.take_turn(&self::config(None, at(0)), Some(at(1)), ids(1), at(60_000)), None);
}

#[test]
fn the_log_tells_of_a_scheduled_backup_that_failed_and_of_no_other() {
    let failed = BackupState::Failed { why: "no such bucket".into(), at: at(7) };
    let of = |state, scheduled| BackupRecord { scheduled, ..record("bak_1", state) };
    let entry = of(failed.clone(), true).entry(false).unwrap();
    assert_eq!((entry.team.as_str(), entry.at, entry.done), ("team_a", at(7), false));
    assert_eq!(entry.what, "could not back up shop-db on its schedule");
    assert_eq!(entry.why, "the backup bak_1 failed: no such bucket");
    assert_eq!(of(failed, false).entry(false), None, "whoever asked for it sees it");
    let complete = BackupState::Complete { dump: dump(), at: at(7) };
    for state in [BackupState::Pending, complete] {
        assert_eq!(of(state, true).entry(false), None);
    }
}

#[test]
fn the_log_tells_what_became_of_a_service_that_waited_for_its_last_backup() {
    let told = |state| record("bak_1", state).entry(true);
    let failed = told(BackupState::Failed { why: "no such bucket".into(), at: at(7) }).unwrap();
    assert_eq!((failed.team.as_str(), failed.at, failed.done), ("team_a", at(7), false));
    assert_eq!(failed.what, "did not delete the marketplace service shop-db");
    assert_eq!(failed.why, "its last backup bak_1 failed: no such bucket");
    let gone = told(BackupState::Complete { dump: dump(), at: at(8) }).unwrap();
    assert_eq!((gone.at, gone.done), (at(8), true));
    assert_eq!(gone.what, "deleted the marketplace service shop-db");
    assert_eq!(gone.why, "its last backup bak_1 is complete");
    assert_eq!(told(BackupState::Pending), None);
}
