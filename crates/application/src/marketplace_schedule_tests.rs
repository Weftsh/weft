use std::time::Duration;

use weft_domain::marketplace::{BackupState, MarketplaceName, WORK_LASTS, WorkEnd};
use weft_ports::{ActivityStore, MarketplaceStore};
use weft_testkit::block_on;

use super::super::ConfigureBackup;
use super::{World, team};

const NAMES: [&str; 2] = ["cache", "shop-db"];

/// `cache` and `shop-db`, running, each backed up every hour from the first on.
fn world() -> World {
    let world = World::new();
    world.buckets.make("backups", "AKIAEXAMPLE", "secret-key-value");
    for name in NAMES {
        world.seed_neon_service(name);
        let hourly = ConfigureBackup {
            endpoint: "https://s3.example.com".into(),
            region: "auto".into(),
            bucket: "backups".into(),
            prefix: None,
            access_key: "AKIAEXAMPLE".into(),
            secret: "secret-key-value".into(),
            schedule: Some("0 * * * *".into()),
        };
        block_on(world.marketplace().configure_backup(&world.buckets, &team(), name, hourly)).unwrap();
    }
    world
}

/// The services a look gave a turn, each with whether that began a backup.
fn look(world: &World) -> Vec<(String, bool)> {
    let turns = block_on(world.marketplace().back_up_what_is_due()).unwrap();
    turns.into_iter().map(|turn| (turn.service.to_string(), turn.began.unwrap().is_some())).collect()
}

fn states(world: &World, name: &str) -> Vec<&'static str> {
    let backups = block_on(world.marketplace().list_backups(&team(), name)).unwrap();
    backups.iter().map(|backup| backup.state.as_str()).collect()
}

#[test]
fn a_look_backs_up_each_service_that_is_due_and_no_other() {
    let world = world();
    assert_eq!(look(&world), []);
    world.clock.advance(Duration::from_secs(3_600));
    assert_eq!(look(&world), NAMES.map(|name| (name.to_owned(), true)));
    assert_eq!(look(&world), []);
    for name in NAMES {
        assert_eq!(states(&world, name), ["pending"]);
    }
    // An hour on, both are at it still.
    world.clock.advance(Duration::from_secs(3_600));
    assert_eq!(look(&world), NAMES.map(|name| (name.to_owned(), false)));
}

/// A server that says that a backup failed, and one that says nothing.
#[test]
fn a_scheduled_backup_that_fails_is_in_the_list_and_in_the_activity_log() {
    let world = world();
    world.clock.advance(Duration::from_secs(3_600));
    look(&world);
    let cache = block_on(world.services.find(&team(), &MarketplaceName::parse("cache").unwrap()));
    let work = cache.unwrap().unwrap().work.unwrap().id;
    let no_space = WorkEnd::Failed("no space".into());
    block_on(world.marketplace().work_ended(&team(), "cache", &work, no_space)).unwrap().unwrap();
    let logged = || block_on(world.activity.recent(&team(), 10)).unwrap();
    assert!(logged().len() == 1 && logged()[0].why.contains("no space"), "{:?}", logged());

    world.clock.advance(WORK_LASTS);
    look(&world);
    assert!(logged().len() == 2 && logged()[0].what.contains("shop-db"), "{:?}", logged());
    assert_eq!(states(&world, "shop-db"), ["pending", "failed"], "and the next has begun");
    let backups = block_on(world.marketplace().list_backups(&team(), "shop-db")).unwrap();
    let BackupState::Failed { why, .. } = &backups[1].state else { panic!("{backups:?}") };
    assert!(logged()[0].why.contains(why.as_str()));
    look(&world);
    assert_eq!(logged().len(), 2);
}
