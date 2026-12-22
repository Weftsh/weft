use std::time::Duration;

use weft_domain::marketplace::{
    BackupRecord, BackupState, Dump, MarketplaceName, ServiceStatus, Sha256Hex, WORK_LASTS, WorkEnd,
};
use weft_domain::{ServiceWorkId, TeamId};
use weft_ports::MarketplaceStore;
use weft_testkit::block_on;

use super::super::{ConfigureBackup, MarketplaceError};
use super::{World, team};

fn bucket(name: &str) -> ConfigureBackup {
    ConfigureBackup {
        endpoint: "https://s3.example.com".into(),
        region: "auto".into(),
        bucket: name.into(),
        prefix: Some("weft".into()),
        access_key: "AKIAEXAMPLE".into(),
        secret: "secret-key-value".into(),
        schedule: None,
    }
}

/// A world with `shop-db` running, its backups going to `backups`.
fn world() -> World {
    let world = World::new();
    world.seed_neon_service("shop-db");
    for name in ["backups", "elsewhere"] {
        world.buckets.make(name, "AKIAEXAMPLE", "secret-key-value");
    }
    block_on(world.marketplace().configure_backup(&world.buckets, &team(), "shop-db", bucket("backups")))
        .unwrap();
    world
}

fn work_of(world: &World, name: &str) -> ServiceWorkId {
    let service = block_on(world.services.find(&team(), &MarketplaceName::parse(name).unwrap()));
    service.unwrap().unwrap().work.expect("work in hand").id
}

fn dumped() -> WorkEnd {
    WorkEnd::BackedUp(Dump { bytes: 42, sha256: Sha256Hex::parse(&"a".repeat(64)).unwrap() })
}

fn back_up(world: &World, name: &str) -> BackupRecord {
    let begun = block_on(world.marketplace().backup(&team(), name)).unwrap();
    let work = work_of(world, name);
    block_on(world.marketplace().work_ended(&team(), name, &work, dumped())).unwrap().expect("not late");
    begun
}

fn status(world: &World, name: &str) -> ServiceStatus {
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
    block_on(m.delete(&team(), "shop-db", false)).unwrap().unwrap();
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
