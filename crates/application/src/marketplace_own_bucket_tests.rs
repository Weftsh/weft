//! Services backed up to the bucket the team has connected (`BackupKey::Teams`).

use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::TestSealer;
use weft_domain::marketplace::{BackupRecord, BackupState, BackupsTo, ServiceStatus};
use weft_domain::{BucketPlace, TeamId};
use weft_ports::{KeyId, MarketplaceStore, SealedKind, Sealer, StorageStore, StoreOperation};
use weft_testkit::block_on;

use super::super::{BackupBucket, ConfigureBackup, MarketplaceError};
use super::backups::{back_up, dumped, found, status, told, work_of};
use super::{World, team};
use crate::Storage;
use crate::key_ring::{KeyRing, Keyed};
use crate::rekey::{Pass, Rekey, Tally};

/// Has the team connect `bucket`, in place of any it had.
fn connect(world: &World, bucket: &str, access_key: &str) {
    connect_for(world, &team(), bucket, access_key);
}

fn connect_for(world: &World, team: &TeamId, bucket: &str, access_key: &str) {
    let secret = "team-secret-value";
    world.buckets.make(bucket, access_key, secret);
    let place = BucketPlace::parse("https://s3.example.com", "auto", bucket, None).unwrap();
    let storage = Storage { team, store: &world.storage, sealer: &world.sealer, clock: &world.clock };
    block_on(storage.connect(&world.buckets, place, access_key, secret)).unwrap();
}

/// Has `shop-db` backed up to the team's own bucket, every minute too.
fn point(world: &World) -> Result<Option<BackupsTo>, MarketplaceError> {
    let own = ConfigureBackup { bucket: BackupBucket::Teams, schedule: Some("* * * * *".to_owned()) };
    let shown = block_on(world.marketplace().configure_backup(&world.buckets, &team(), "shop-db", own))?;
    Ok(shown.backups_to)
}

/// `shop-db` runs, and is backed up to the team's bucket, `shared`.
fn world() -> World {
    let world = World::new();
    world.seed_neon_service("shop-db");
    connect(&world, "shared", "AKIAFIRST");
    let to = point(&world).unwrap().expect("a bucket");
    assert_eq!((to.place.bucket.as_str(), to.own_bucket), ("shared", true));
    assert_eq!(to.schedule.map(|schedule| schedule.to_string()).as_deref(), Some("* * * * *"));
    world
}

/// What the team may do to its bucket so that it is not the one it was.
const CHANGES: [fn(&World); 2] = [
    |world| assert!(block_on(world.storage.disconnect(&team())).unwrap()),
    |world| connect(world, "another", "AKIAOTHER"),
];

const CHANGED: &str =
    "the team's bucket changed: the service's backups go to shared/weft at https://s3.example.com";

#[test]
fn a_team_with_no_bucket_is_told_to_connect_one_and_one_that_does_not_open_is_not_kept() {
    let world = World::new();
    let service = world.seed_neon_service("shop-db");
    connect_for(&world, &TeamId::parse("team_b").unwrap(), "theirs", "AKIATHEIRS");
    let refused = point(&world).unwrap_err();
    assert_eq!(refused, MarketplaceError::NoTeamBucket, "another team's is none of its own");
    assert!(refused.to_string().contains("`weft storage connect`"), "{refused}");

    connect(&world, "shared", "AKIAFIRST");
    let store = world.buckets.make("shared", "AKIAFIRST", "team-secret-value");
    store.deny(StoreOperation::Delete);
    let refused = point(&world).unwrap_err().to_string();
    assert!(refused.contains("cannot delete objects"), "{refused}");
    assert_eq!(block_on(world.services.backup_config(&team(), &service.id)), Ok(None));
}

#[test]
fn each_backup_goes_by_the_key_the_team_has_for_its_bucket_now() {
    let world = world();
    for access_key in ["AKIAFIRST", "AKIASECOND"] {
        connect(&world, "shared", access_key);
        block_on(world.marketplace().backup(&team(), "shop-db")).unwrap();
        let work = told(&world).expect("a backup");
        assert_eq!((work.place.bucket.as_str(), work.access_key.as_str()), ("shared", access_key));
        assert_eq!(work.secret, "team-secret-value");
        let ended = world.marketplace();
        block_on(ended.work_ended(&team(), "shop-db", &work.id, dumped())).unwrap().unwrap();
    }
}

#[test]
fn nothing_begins_once_the_team_has_another_bucket_or_none_until_the_service_is_pointed_there_again() {
    for change in CHANGES {
        let world = world();
        let kept = back_up(&world, "shop-db");
        let m = world.marketplace();
        change(&world);
        for refused in [
            block_on(m.backup(&team(), "shop-db")).unwrap_err(),
            block_on(m.restore(&team(), "shop-db", kept.id.as_str())).unwrap_err(),
        ] {
            assert!(refused.to_string().starts_with(CHANGED), "{refused}");
        }
        let undeleted = block_on(m.delete(&team(), "shop-db", Default::default())).unwrap_err().to_string();
        assert!(undeleted.contains("is not the one its backups went to"), "{undeleted}");
        assert_eq!(
            (status(&world, "shop-db"), found(&world, "shop-db").work),
            (ServiceStatus::Running, None)
        );

        connect(&world, "another", "AKIAOTHER");
        point(&world).unwrap();
        let elsewhere = block_on(m.restore(&team(), "shop-db", kept.id.as_str())).unwrap_err().to_string();
        assert!(elsewhere.contains("it is in the bucket shared at"), "{elsewhere}");
        connect(&world, "shared", "AKIAFIRST");
        point(&world).unwrap();
        block_on(m.restore(&team(), "shop-db", kept.id.as_str())).unwrap();
        assert_eq!(told(&world).expect("a restore").place.bucket, "shared");
    }
}

/// A schedule asks nobody whether the bucket is still there.
#[test]
fn a_backup_its_schedule_begins_once_the_teams_bucket_changed_has_failed_with_why() {
    for change in CHANGES {
        let world = world();
        change(&world);
        world.clock.advance(Duration::from_secs(60));
        assert_eq!(block_on(world.marketplace().back_up_what_is_due()).unwrap().len(), 1);
        assert_eq!(told(&world), None);
        let listed = block_on(world.marketplace().list_backups(&team(), "shop-db")).unwrap();
        let [BackupRecord { scheduled: true, state: BackupState::Failed { why, .. }, .. }] = &listed[..]
        else {
            panic!("{listed:?}")
        };
        assert!(why.contains(CHANGED), "{why}");
    }
}

#[test]
fn a_service_says_that_the_teams_bucket_changed_until_it_is_pointed_there_again() {
    for change in CHANGES {
        let world = world();
        let changed = || block_on(world.marketplace().show(&team(), "shop-db")).unwrap().bucket_changed;
        assert!(!changed());
        connect(&world, "shared", "AKIASECOND");
        assert!(!changed(), "another key for the same bucket");
        change(&world);
        assert!(changed());
        connect(&world, "another", "AKIAOTHER");
        point(&world).unwrap();
        assert!(!changed());
    }
}

#[test]
fn work_in_hand_as_the_teams_bucket_changes_has_failed_with_why_and_is_never_sent_to_the_new_one() {
    for change in CHANGES {
        for (restores, was_told) in [(false, false), (false, true), (true, false), (true, true)] {
            let world = world();
            let kept = back_up(&world, "shop-db");
            let m = world.marketplace();
            if restores {
                block_on(m.restore(&team(), "shop-db", kept.id.as_str())).unwrap();
            } else {
                block_on(m.backup(&team(), "shop-db")).unwrap();
            }
            assert!(!was_told || told(&world).is_some());
            let late = work_of(&world, "shop-db");
            change(&world);
            assert_eq!(told(&world), None);
            let after = found(&world, "shop-db");
            let why = if restores {
                assert_eq!(after.status, ServiceStatus::Failed);
                after.detail.expect("why")
            } else {
                assert_eq!(after.status, ServiceStatus::Running);
                let listed = block_on(m.list_backups(&team(), "shop-db")).unwrap();
                let BackupState::Failed { why, .. } = listed[0].state.clone() else { panic!("{listed:?}") };
                why
            };
            assert!(why.contains(CHANGED) && !why.contains("AKIA"), "{why}");
            assert_eq!(block_on(m.work_ended(&team(), "shop-db", &late, dumped())), Ok(None));
        }
    }
}

/// The release before reads every row of these, and does not start over one that opens under no key it holds.
#[test]
fn a_service_on_the_teams_bucket_keeps_a_value_that_opens_under_the_key_and_goes_with_a_change_of_it() {
    let world = world();
    let under = |id: &str, key: &str| -> Keyed<dyn Sealer> {
        Keyed::new(KeyId::parse(id).unwrap(), Arc::new(TestSealer::under(key)))
    };
    let tally = |ring: &KeyRing<dyn Sealer>| {
        block_on(Rekey { values: &world.services, ring }.tally(SealedKind::BackupSecrets)).unwrap()
    };
    assert_eq!(tally(&KeyRing::settled(under("first", ""))), Tally { kept: 1, ..Tally::default() });
    let switched = KeyRing::switched(under("next", "next"), under("first", ""));
    let pass = block_on(Rekey { values: &world.services, ring: &switched }.pass(SealedKind::BackupSecrets));
    assert_eq!(pass, Ok(Pass { resealed: 1, ..Pass::default() }));
    assert_eq!(tally(&KeyRing::settled(under("next", "next"))), Tally { kept: 1, ..Tally::default() });

    block_on(world.marketplace().backup(&team(), "shop-db")).unwrap();
    assert_eq!(
        told(&world).expect("a backup").secret,
        "team-secret-value",
        "the team's key is what opens it"
    );
}
