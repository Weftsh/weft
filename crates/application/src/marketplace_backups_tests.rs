use std::time::Duration;

use weft_domain::marketplace::{
    BackupKey, BackupRecord, BackupState, Deletion, Dump, MarketplaceBackupConfig, MarketplaceName,
    MarketplaceService, NewWork, ServiceChange, ServiceStatus, Sha256Hex, WORK_LASTS, WorkEnd,
};
use weft_domain::{BackupId, ServerId, ServiceWorkId, TeamId};
use weft_ports::{Clock, MarketplaceStore};
use weft_testkit::block_on;

use super::super::{BackupBucket, ConfigureBackup, GivenBucket, MarketplaceError, WorkToRun};
use super::{World, team};

pub(super) fn bucket(name: &str) -> ConfigureBackup {
    let given = GivenBucket {
        endpoint: "https://s3.example.com".into(),
        region: "auto".into(),
        bucket: name.into(),
        prefix: Some("weft".into()),
        access_key: "AKIAEXAMPLE".into(),
        secret: "secret-key-value".into(),
    };
    ConfigureBackup { bucket: BackupBucket::Given(given), schedule: None }
}

/// A world with `shop-db` running, its backups going to `backups`.
pub(super) fn world() -> World {
    let world = World::new();
    world.seed_neon_service("shop-db");
    for name in ["backups", "elsewhere"] {
        world.buckets.make(name, "AKIAEXAMPLE", "secret-key-value");
    }
    block_on(world.marketplace().configure_backup(&world.buckets, &team(), "shop-db", bucket("backups")))
        .unwrap();
    world
}

pub(super) fn found(world: &World, name: &str) -> MarketplaceService {
    block_on(world.services.find(&team(), &MarketplaceName::parse(name).unwrap())).unwrap().unwrap()
}

pub(super) fn work_of(world: &World, name: &str) -> ServiceWorkId {
    found(world, name).work.expect("work in hand").id
}

pub(super) fn dumped() -> WorkEnd {
    WorkEnd::BackedUp(Dump { bytes: 42, sha256: Sha256Hex::parse(&"a".repeat(64)).unwrap() })
}

pub(super) fn back_up(world: &World, name: &str) -> BackupRecord {
    let begun = block_on(world.marketplace().backup(&team(), name)).unwrap();
    let work = work_of(world, name);
    block_on(world.marketplace().work_ended(&team(), name, &work, dumped())).unwrap().expect("not late");
    begun
}

pub(super) fn status(world: &World, name: &str) -> ServiceStatus {
    block_on(world.marketplace().show(&team(), name)).unwrap().service.status
}

#[test]
fn backs_a_service_up_and_restores_it() {
    let world = world();
    let begun = back_up(&world, "shop-db");
    assert_eq!(begun.state, BackupState::Pending);
    let listed = block_on(world.marketplace().list_backups(&team(), "shop-db")).unwrap();
    assert_eq!(
        listed.iter().map(|b| (&b.id, b.state.as_str())).collect::<Vec<_>>(),
        [(&begun.id, "complete")]
    );

    block_on(world.marketplace().restore(&team(), "shop-db", begun.id.as_str())).unwrap();
    assert_eq!(status(&world, "shop-db"), ServiceStatus::Restoring);
    let work = work_of(&world, "shop-db");
    block_on(world.marketplace().work_ended(&team(), "shop-db", &work, WorkEnd::Restored)).unwrap().unwrap();
    assert_eq!(status(&world, "shop-db"), ServiceStatus::Running);
}

#[test]
fn a_backup_asked_for_while_one_or_a_restore_runs_is_refused_and_leaves_no_record() {
    let world = world();
    let whole = back_up(&world, "shop-db");
    let m = world.marketplace();
    block_on(m.restore(&team(), "shop-db", whole.id.as_str())).unwrap();
    for _ in 0..3 {
        let refused = block_on(m.backup(&team(), "shop-db")).unwrap_err().to_string();
        assert_eq!(refused, "shop-db is being restored: try again once that ends");
    }
    let again = block_on(m.restore(&team(), "shop-db", whole.id.as_str())).unwrap_err();
    assert!(matches!(again, MarketplaceError::NotNow { status: ServiceStatus::Restoring, .. }), "{again}");
    assert_eq!(block_on(m.list_backups(&team(), "shop-db")).unwrap().len(), 1);
}

#[test]
fn a_server_that_says_nothing_more_leaves_its_service_free_again() {
    let world = world();
    let m = world.marketplace();
    let first = block_on(m.backup(&team(), "shop-db")).unwrap();
    let late = work_of(&world, "shop-db");
    world.clock.advance(WORK_LASTS);
    let listed = block_on(m.list_backups(&team(), "shop-db")).unwrap();
    assert!(matches!(&listed[0].state, BackupState::Failed { why, .. } if why.contains("did not say")));
    assert_eq!(status(&world, "shop-db"), ServiceStatus::Running);
    assert_eq!(block_on(m.work_ended(&team(), "shop-db", &late, dumped())).unwrap(), None);

    let second = back_up(&world, "shop-db");
    let listed = block_on(m.list_backups(&team(), "shop-db")).unwrap();
    assert_eq!(listed.iter().map(|b| &b.id).collect::<Vec<_>>(), [&second.id, &first.id]);
}

#[test]
fn a_service_deleted_by_mistake_is_restored_into_another() {
    let world = world();
    let kept = back_up(&world, "shop-db");
    let m = world.marketplace();
    world.seed_neon_service("shop-db-2");
    block_on(m.configure_backup(&world.buckets, &team(), "shop-db-2", bucket("backups"))).unwrap();

    let early = block_on(m.restore(&team(), "shop-db-2", kept.id.as_str())).unwrap_err().to_string();
    assert!(early.contains("is of shop-db, which the team still has"), "{early}");

    world.clock.advance(Duration::from_secs(1));
    block_on(m.delete(&team(), "shop-db", false, false)).unwrap().unwrap();
    let offered = block_on(m.list_backups(&team(), "shop-db-2")).unwrap();
    assert_eq!(offered.iter().map(|b| b.service_name.as_str()).collect::<Vec<_>>(), ["shop-db"]);

    block_on(m.configure_backup(&world.buckets, &team(), "shop-db-2", bucket("elsewhere"))).unwrap();
    let missing = block_on(m.restore(&team(), "shop-db-2", kept.id.as_str())).unwrap_err().to_string();
    assert!(missing.contains("it is in the bucket backups at https://s3.example.com"), "{missing}");

    block_on(m.configure_backup(&world.buckets, &team(), "shop-db-2", bucket("backups"))).unwrap();
    block_on(m.restore(&team(), "shop-db-2", kept.id.as_str())).unwrap();
    assert_eq!(status(&world, "shop-db-2"), ServiceStatus::Restoring);
}

#[test]
fn no_other_team_reads_restores_or_ends_a_backup() {
    let world = world();
    let whole = back_up(&world, "shop-db");
    let (m, theirs) = (world.marketplace(), TeamId::parse("team_b").unwrap());
    assert!(block_on(m.list_backups(&theirs, "shop-db")).is_err());
    assert!(block_on(m.restore(&theirs, "shop-db", whole.id.as_str())).is_err());
    block_on(m.backup(&team(), "shop-db")).unwrap();
    let work = work_of(&world, "shop-db");
    assert_eq!(block_on(m.work_ended(&theirs, "shop-db", &work, dumped())).unwrap(), None);
    assert_eq!(status(&world, "shop-db"), ServiceStatus::BackingUp);
}

/// What `srv_1` is told is in hand on `shop-db`.
pub(super) fn told(world: &World) -> Option<WorkToRun> {
    let srv_1 = ServerId::parse("srv_1").unwrap();
    let mut told = block_on(world.marketplace().on_server(&team(), &srv_1)).unwrap();
    assert!(!format!("{told:?}").contains("secret-key-value"), "{told:?}");
    told.to_run.remove(0).work
}

#[test]
fn work_is_handed_out_until_it_ended_or_is_past_its_end() {
    let world = world();
    let m = world.marketplace();
    assert_eq!(told(&world), None);
    let begun = block_on(m.backup(&team(), "shop-db")).unwrap();
    let work = told(&world).expect("a backup");
    assert_eq!((&work.id, work.until), (&work_of(&world, "shop-db"), world.clock.now().plus(WORK_LASTS)));
    assert_eq!((work.command[0].as_str(), &work.restores), ("pg_dump", &None));
    assert_eq!((&work.object, &work.place), (&begun.object_key, &begun.place));
    assert_eq!((work.access_key.as_str(), work.secret.as_str()), ("AKIAEXAMPLE", "secret-key-value"));
    let WorkEnd::BackedUp(dump) = dumped() else { panic!("a dump") };
    block_on(m.work_ended(&team(), "shop-db", &work.id, dumped())).unwrap().unwrap();
    assert_eq!(told(&world), None);

    block_on(m.restore(&team(), "shop-db", begun.id.as_str())).unwrap();
    let work = told(&world).expect("a restore");
    assert_eq!((work.command[0].as_str(), work.restores, work.object), ("sh", Some(dump), begun.object_key));
    world.clock.advance(WORK_LASTS - Duration::from_millis(1));
    assert!(told(&world).is_some());
    world.clock.advance(Duration::from_millis(1));
    assert_eq!(told(&world), None, "past its end");
}

fn change_config(world: &World, change: impl Fn(&mut MarketplaceBackupConfig)) {
    let id = found(world, "shop-db").id;
    let mut config = block_on(world.services.backup_config(&team(), &id)).unwrap().unwrap();
    change(&mut config);
    block_on(world.services.set_backup_config(config)).unwrap();
}

type Breaks = fn(&World);

/// `GiveUp` in `specs/tla/ServiceOps.tla`.
#[test]
fn a_backup_that_cannot_be_handed_out_has_failed_at_once_with_why() {
    let no_key: Breaks = |world| {
        change_config(world, |config| {
            let access_key = "AKIAEXAMPLE".to_owned();
            config.key = BackupKey::Own { access_key, sealed_secret: vec![9, 9, 9] };
        });
    };
    let elsewhere: Breaks = |world| change_config(world, |config| config.place.bucket = "elsewhere".into());
    let no_bucket: Breaks = |world| {
        block_on(world.services.clear_backup_config(&team(), &found(world, "shop-db").id)).map(drop).unwrap();
    };
    let cases = [
        (no_key, "the key of its bucket no longer opens"),
        (elsewhere, "go to another bucket since it began"),
        (no_bucket, "has no bucket for its backups any more"),
    ];
    for (breaks, says) in cases {
        for was_told in [false, true] {
            let world = world();
            block_on(world.marketplace().backup(&team(), "shop-db")).unwrap();
            assert!(!was_told || told(&world).is_some());
            let late = work_of(&world, "shop-db");
            breaks(&world);
            assert_eq!(told(&world), None, "{says}");
            assert_eq!(found(&world, "shop-db").status, ServiceStatus::Running);
            let listed = block_on(world.marketplace().list_backups(&team(), "shop-db")).unwrap();
            let BackupState::Failed { why, .. } = &listed[0].state else { panic!("{says}: {listed:?}") };
            assert!(why.contains(says) && !why.contains("AKIAEXAMPLE"), "{why}");
            // The server had it, and was done before it heard that it is over.
            let word = block_on(world.marketplace().work_ended(&team(), "shop-db", &late, dumped()));
            assert_eq!(word, Ok(None));
        }
    }
}

/// Begun in the store itself, as `restore` refuses what has no size and no SHA-256 already.
#[test]
fn a_restore_without_a_size_and_a_sha_256_has_failed_at_once_with_why() {
    let world = world();
    let failed = block_on(world.marketplace().backup(&team(), "shop-db")).unwrap().id;
    let end = WorkEnd::Failed("no space".to_owned());
    block_on(world.marketplace().work_ended(&team(), "shop-db", &work_of(&world, "shop-db"), end)).unwrap();
    for (backup, says) in [
        (BackupId::parse("bak_none").unwrap(), "is gone, or does not say its size and SHA-256"),
        (failed, "it is failed, and only a complete one can be restored"),
    ] {
        let (name, id) = (MarketplaceName::parse("shop-db").unwrap(), ServiceWorkId::parse("wrk_r").unwrap());
        let restore = NewWork::Restore(backup);
        block_on(world.services.begin(&team(), &name, id, restore, world.clock.now())).unwrap().unwrap();
        assert_eq!(told(&world), None);
        let after = found(&world, "shop-db");
        assert_eq!((after.status, after.work), (ServiceStatus::Failed, None));
        assert!(after.detail.as_ref().is_some_and(|why| why.contains(says)), "{:?}", after.detail);
    }
}

/// What its server says of the service besides, in the same words, is on nothing any more.
#[test]
fn a_service_is_gone_once_its_server_says_that_its_last_backup_is_complete() {
    use super::super::{SaidOfService, WordOnService};
    let world = world();
    let (service, now) = (found(&world, "shop-db"), world.clock.now());
    let bak_1 = BackupId::parse("bak_1").unwrap();
    let place = weft_domain::BucketPlace::parse("https://s3.example.com", "auto", "backups", None).unwrap();
    let last = NewWork::LastBackup(
        Box::new(service.new_backup(bak_1.clone(), place, now)),
        Deletion { redeploy: true },
    );
    let work = ServiceWorkId::parse("wrk_1").unwrap();
    block_on(world.services.begin(&team(), &service.name, work.clone(), last, now)).unwrap().unwrap();
    let stands = SaidOfService::Stands(ServiceChange::Stopped("it ended".to_owned()));
    let word = WordOnService { stands: Some(stands), ended: Some((work, dumped())) };
    let words = std::collections::BTreeMap::from([(service.id.clone(), word)]);
    let srv_1 = ServerId::parse("srv_1").unwrap();
    let heard = block_on(world.marketplace().heard(&team(), &srv_1, words)).unwrap();
    assert_eq!((heard.its_own, heard.changed), (1, true));
    assert_eq!(block_on(world.services.find(&team(), &service.name)), Ok(None));
    let left = block_on(world.services.backups_of_deleted(&team(), &service.template)).unwrap();
    assert_eq!(left.iter().map(|record| &record.id).collect::<Vec<_>>(), [&bak_1]);
}
